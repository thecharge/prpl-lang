//! CLI wiring for fail-closed TLS target validation and capability receipts (`Task 1.4`).

use super::{compiler_flag, find_flag_value};
use prpl_backend_c11::{
    BuildOptions, CrossTarget, TlsProvider, capabilities_receipt_path, module_uses_tls,
    validate_tls_target, write_capabilities_receipt,
};
use prpl_pir::PirModule;
use std::path::{Path, PathBuf};

fn parse_tls_provider(args: &[String]) -> Result<TlsProvider, u8> {
    let has_flag = args.iter().any(|arg| arg == "--tls");
    if !has_flag {
        return Ok(TlsProvider::DynamicOpenSsl);
    }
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

pub(super) fn resolve_build_options(
    pir: &PirModule,
    target: CrossTarget,
    args: &[String],
) -> Result<BuildOptions, u8> {
    let tls_provider = parse_tls_provider(args)?;
    let requires_tls = module_uses_tls(pir);
    let explicit_target = args.iter().any(|arg| arg == "--target");
    let effective_target = if requires_tls
        && !explicit_target
        && target == CrossTarget::HostNative
        && cfg!(target_os = "linux")
    {
        if cfg!(target_arch = "aarch64") {
            CrossTarget::LinuxGnuAarch64
        } else {
            CrossTarget::LinuxGnuX86_64
        }
    } else {
        target
    };
    if let Err(err) = validate_tls_target(effective_target, tls_provider, requires_tls) {
        eprintln!("{err}");
        return Err(3);
    }
    Ok(BuildOptions {
        target: effective_target,
        opt_level: if compiler_flag(args, "--no-optimize") {
            2
        } else {
            3
        },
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
