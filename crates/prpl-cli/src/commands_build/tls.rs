//! CLI wiring for fail-closed TLS target validation, FIPS mode, and capability receipts (`Task 1.4`).

use super::{compiler_flag, find_flag_value};
use prpl_backend_c11::{
    BuildOptions, CrossTarget, TlsProvider, capabilities_receipt_path, module_uses_tls,
    validate_tls_target, write_capabilities_receipt,
};
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirPrintPart, PirStmt};
use std::path::{Path, PathBuf};

/// Return `true` when `--fips` or `PRPL_FIPS=1` enables FIPS provider delegation mode.
pub(crate) fn fips_mode_enabled(args: &[String]) -> bool {
    compiler_flag(args, "--fips")
        || std::env::var(prpl_constants::env::FIPS).ok().as_deref() == Some("1")
}

/// Validate FIPS provider delegation constraints (rejects non-FIPS profiles and disabled/mbedTLS).
pub(crate) fn validate_fips_options(args: &[String], tls_provider: TlsProvider) -> Result<(), u8> {
    if !fips_mode_enabled(args) {
        return Ok(());
    }
    if matches!(tls_provider, TlsProvider::None | TlsProvider::StaticMbedTls) {
        eprintln!(
            prpl_diag::cli_message!(fips_tls_rejected),
            tls_provider.as_str()
        );
        return Err(3);
    }
    if let Some(profile) = find_flag_value(args, "--profile")
        && !matches!(
            profile,
            "standard" | "pqc-hybrid" | "pqc-cnsa2" | "safety-c11"
        )
    {
        eprintln!(prpl_diag::cli_message!(fips_profile_rejected), profile);
        return Err(3);
    }
    Ok(())
}

fn parse_tls_provider(args: &[String]) -> Result<TlsProvider, u8> {
    let Some(raw) = find_flag_value(args, "--tls") else {
        eprintln!(prpl_diag::cli_message!(option_value), "--tls");
        return Err(3);
    };
    TlsProvider::parse(raw).ok_or_else(|| {
        eprintln!(prpl_diag::cli_message!(option_value), "--tls");
        3
    })
}

fn static_tls_dir(provider: TlsProvider) -> Option<PathBuf> {
    let key = match provider {
        TlsProvider::StaticOpenSsl => prpl_constants::env::STATIC_OPENSSL_DIR,
        TlsProvider::StaticMbedTls => prpl_constants::env::STATIC_MBEDTLS_DIR,
        TlsProvider::DynamicOpenSsl | TlsProvider::None => return None,
    };
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

const fn linux_gnu_host_target() -> CrossTarget {
    if cfg!(target_arch = "aarch64") {
        CrossTarget::LinuxGnuAarch64
    } else {
        CrossTarget::LinuxGnuX86_64
    }
}

struct UnconditionalTlsFinder<'a> {
    http_bindings: Vec<&'a str>,
    net_bindings: Vec<&'a str>,
    has_db: bool,
}

impl UnconditionalTlsFinder<'_> {
    fn is_tls_method(&self, receiver: &PirExpr, method: &str) -> bool {
        let PirExpr::Var(name, _) = receiver else {
            return false;
        };
        (method == "serve_tls" && self.http_bindings.iter().any(|b| b == name))
            || (method.starts_with("tls_") && self.net_bindings.iter().any(|b| b == name))
    }

    fn str_requires_tls(&self, s: &str) -> bool {
        let has_net = !self.http_bindings.is_empty() || !self.net_bindings.is_empty();
        (has_net && s.contains("https://"))
            || (self.has_db
                && (s.contains("sslmode=require")
                    || s.contains("sslmode=verify-ca")
                    || s.contains("sslmode=verify-full")))
    }
}

impl Visitor for UnconditionalTlsFinder<'_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        if let PirStmt::If { cond, .. } = stmt {
            return self.expr(cond);
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::MethodCall {
                receiver, method, ..
            } if self.is_tls_method(receiver, method) => Err(()),
            PirExpr::Text(s) if self.str_requires_tls(s) => Err(()),
            PirExpr::Format(parts)
                if parts
                    .iter()
                    .any(|p| matches!(p, PirPrintPart::Lit(s) if self.str_requires_tls(s))) =>
            {
                Err(())
            }
            _ => walk_expr(self, expr),
        }
    }
}

/// Return `true` when the module's entry path executes TLS unconditionally (outside `if` branches).
fn module_requires_tls_unconditionally(module: &PirModule) -> bool {
    let bindings = |path: &str| -> Vec<&str> {
        module
            .imports
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, alias)| alias.as_str())
            .collect()
    };
    let mut finder = UnconditionalTlsFinder {
        http_bindings: bindings("std/http"),
        net_bindings: bindings("std/net"),
        has_db: module.imports.iter().any(|(p, _)| p == "std/db"),
    };
    if finder.block(&module.main_stmts).is_err() {
        return true;
    }
    module
        .functions
        .iter()
        .find(|f| f.name == "main")
        .is_some_and(|f| finder.block(&f.body).is_err())
}

fn promote_gnu_host(target: CrossTarget, explicit_target: bool) -> CrossTarget {
    if !explicit_target && target == CrossTarget::HostNative && cfg!(target_os = "linux") {
        linux_gnu_host_target()
    } else {
        target
    }
}

fn select_tls_and_target(
    pir: &PirModule,
    target: CrossTarget,
    args: &[String],
) -> Result<(CrossTarget, TlsProvider, bool), u8> {
    let explicit_tls = args.iter().any(|arg| arg == "--tls");
    let explicit_target = args.iter().any(|arg| arg == "--target");
    let uses_tls = module_uses_tls(pir);
    let unconditional_tls = uses_tls && module_requires_tls_unconditionally(pir);
    if explicit_tls {
        let provider = parse_tls_provider(args)?;
        let req = if provider == TlsProvider::None {
            unconditional_tls
        } else {
            uses_tls
        };
        let tgt = if provider == TlsProvider::DynamicOpenSsl {
            promote_gnu_host(target, explicit_target)
        } else {
            target
        };
        return Ok((tgt, provider, req));
    }
    if unconditional_tls || fips_mode_enabled(args) {
        let tgt = promote_gnu_host(target, explicit_target);
        return Ok((tgt, TlsProvider::DynamicOpenSsl, unconditional_tls));
    }
    let provider = if target.is_linux_musl() {
        TlsProvider::None
    } else {
        TlsProvider::DynamicOpenSsl
    };
    Ok((target, provider, false))
}

pub(super) fn resolve_build_options(
    pir: &PirModule,
    target: CrossTarget,
    args: &[String],
) -> Result<BuildOptions, u8> {
    let (effective_target, tls_provider, requires_tls) = select_tls_and_target(pir, target, args)?;
    validate_fips_options(args, tls_provider)?;
    if let Err(err) = validate_tls_target(effective_target, tls_provider, requires_tls) {
        eprintln!("{err}");
        return Err(3);
    }
    let opt_level = if compiler_flag(args, "--debug") {
        0
    } else if compiler_flag(args, "--no-optimize") {
        2
    } else {
        3
    };
    Ok(BuildOptions {
        target: effective_target,
        opt_level,
        small: compiler_flag(args, "--small"),
        tls_provider,
        requires_tls,
        emit_capabilities: true,
        static_tls_lib_dir: static_tls_dir(tls_provider),
        ..BuildOptions::default()
    })
}

pub(super) fn ensure_capabilities_receipt(
    bin: &Path,
    options: &BuildOptions,
) -> Result<(), String> {
    if !options.emit_capabilities || capabilities_receipt_path(bin).exists() {
        return Ok(());
    }
    let linker = if prpl_backend::toolchain::command("zig").is_ok() {
        "zig"
    } else {
        "cc"
    };
    write_capabilities_receipt(bin, linker, options)
        .map(|_| ())
        .map_err(|err| err.to_string())
}

#[cfg(test)]
#[path = "tls_tests.rs"]
mod tests;
