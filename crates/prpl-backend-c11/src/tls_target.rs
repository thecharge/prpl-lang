//! Compile-time TLS target validation and machine-readable `<out>.capabilities.json` receipts.

use crate::cross::{BuildOptions, CrossTarget};
use std::fmt;
use std::path::{Path, PathBuf};

/// Typed error for compile-time TLS target validation and capability receipt I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TlsTargetError {
    /// Program requires TLS, but TLS was explicitly disabled (`--tls none`).
    Disabled,
    /// Program requires TLS on a static musl target without a static TLS provider.
    StaticMuslDynamicOpenSsl {
        /// Target triple string (e.g. `x86_64-linux-musl`).
        triple: &'static str,
    },
    /// Failed to write `<out>.capabilities.json`.
    ReceiptIo {
        /// Receipt file path.
        path: PathBuf,
        /// Underlying OS I/O error text.
        detail: String,
    },
}

impl fmt::Display for TlsTargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disabled => write!(
                f,
                "TLS is required by this program, but TLS is disabled (`--tls none`). \
                 Select `--tls dynamic-openssl` with a dynamic target (e.g. `x86_64-linux-gnu`) \
                 or link static TLS (`--tls static-openssl` or `--tls static-mbedtls`)."
            ),
            Self::StaticMuslDynamicOpenSsl { triple } => write!(
                f,
                "static musl target `{triple}` cannot load dynamic OpenSSL (`libssl.so.3`) via `dlopen`. \
                 Build with `--target x86_64-linux-gnu` or `--target aarch64-linux-gnu` for dynamic OpenSSL, \
                 or link static TLS (`--tls static-openssl` or `--tls static-mbedtls`)."
            ),
            Self::ReceiptIo { path, detail } => {
                write!(
                    f,
                    "failed to write capabilities receipt {}: {detail}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for TlsTargetError {}

/// TLS runtime provider selected for native C11 builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TlsProvider {
    /// Dynamic OpenSSL 3 loaded at runtime via `dlopen("libssl.so.3")`.
    #[default]
    DynamicOpenSsl,
    /// Statically linked OpenSSL 3 (`-DPRPL_TLS_STATIC_OPENSSL -lssl -lcrypto`).
    StaticOpenSsl,
    /// Statically linked mbedTLS (`-DPRPL_TLS_STATIC_MBEDTLS -lmbedtls -lmbedx509 -lmbedcrypto`).
    StaticMbedTls,
    /// TLS disabled (fails closed when the compiled module requires TLS).
    None,
}

impl TlsProvider {
    /// Parse a user-facing TLS provider name.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "dynamic-openssl" | "openssl" => Some(Self::DynamicOpenSsl),
            "static-openssl" => Some(Self::StaticOpenSsl),
            "static-mbedtls" | "mbedtls" => Some(Self::StaticMbedTls),
            "none" | "disabled" => Some(Self::None),
            _ => None,
        }
    }

    /// Stable machine-readable provider identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DynamicOpenSsl => "dynamic-openssl",
            Self::StaticOpenSsl => "static-openssl",
            Self::StaticMbedTls => "static-mbedtls",
            Self::None => "none",
        }
    }
}

/// Fail-closed validation ensuring TLS-requiring programs cannot silently build
/// a static musl binary whose runtime `dlopen("libssl.so.3")` will fail.
pub fn validate_tls_target(
    target: CrossTarget,
    provider: TlsProvider,
    requires_tls: bool,
) -> Result<(), TlsTargetError> {
    if !requires_tls {
        return Ok(());
    }
    if provider == TlsProvider::None {
        return Err(TlsTargetError::Disabled);
    }
    if target.is_linux_musl() && provider == TlsProvider::DynamicOpenSsl {
        return Err(TlsTargetError::StaticMuslDynamicOpenSsl {
            triple: target.zig_triple(),
        });
    }
    Ok(())
}

pub(crate) fn push_tls_compile_flags(args: &mut Vec<String>, provider: TlsProvider) {
    match provider {
        TlsProvider::DynamicOpenSsl => {}
        TlsProvider::StaticOpenSsl => args.push("-DPRPL_TLS_STATIC_OPENSSL=1".into()),
        TlsProvider::StaticMbedTls => args.push("-DPRPL_TLS_STATIC_MBEDTLS=1".into()),
        TlsProvider::None => args.push("-DPRPL_TLS_DISABLED=1".into()),
    }
}

pub(crate) fn push_tls_link_flags(
    args: &mut Vec<String>,
    provider: TlsProvider,
    lib_dir: Option<&Path>,
) {
    match provider {
        TlsProvider::DynamicOpenSsl | TlsProvider::None => {}
        TlsProvider::StaticOpenSsl => {
            if let Some(dir) = lib_dir {
                args.push(format!("-L{}", dir.display()));
            }
            args.extend(["-lssl".into(), "-lcrypto".into()]);
        }
        TlsProvider::StaticMbedTls => {
            if let Some(dir) = lib_dir {
                args.push(format!("-L{}", dir.display()));
            }
            args.extend([
                "-lmbedtls".into(),
                "-lmbedx509".into(),
                "-lmbedcrypto".into(),
            ]);
        }
    }
}

/// Machine-readable target capability receipt emitted as `<out>.capabilities.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetCapabilitiesReceipt {
    /// Target triple string.
    pub target: String,
    /// Compiler / linker driver used (`zig`, `gcc`, `clang`, `cc`).
    pub linker: String,
    /// C library family (`musl`, `glibc`, `darwin`, `mingw`, `bsd`).
    pub libc: String,
    /// Whether PIE hardening is enabled for this binary.
    pub pie: bool,
    /// Effective TLS provider identifier.
    pub tls_provider: String,
    /// Supported TLS capability tags for the built binary.
    pub tls_capabilities: Vec<String>,
}

impl TargetCapabilitiesReceipt {
    /// Serialize the receipt as deterministic pretty-printed JSON.
    pub fn to_json(&self) -> String {
        let caps = self
            .tls_capabilities
            .iter()
            .map(|cap| format!("\"{}\"", crate::escape_c_str(cap)))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            concat!(
                "{{\n",
                "  \"target\": \"{}\",\n",
                "  \"linker\": \"{}\",\n",
                "  \"libc\": \"{}\",\n",
                "  \"pie\": {},\n",
                "  \"tls_provider\": \"{}\",\n",
                "  \"tls_capabilities\": [{}]\n",
                "}}\n"
            ),
            crate::escape_c_str(&self.target),
            crate::escape_c_str(&self.linker),
            crate::escape_c_str(&self.libc),
            self.pie,
            crate::escape_c_str(&self.tls_provider),
            caps,
        )
    }
}

const fn target_libc(target: CrossTarget) -> &'static str {
    if target.is_linux_musl() {
        "musl"
    } else if target.is_linux_gnu() {
        "glibc"
    } else if matches!(target, CrossTarget::MacosX86_64 | CrossTarget::MacosAarch64) {
        "darwin"
    } else if matches!(
        target,
        CrossTarget::WindowsX86_64 | CrossTarget::WindowsAarch64
    ) {
        "mingw"
    } else {
        "bsd"
    }
}

fn tls_capabilities_for(target: CrossTarget, provider: TlsProvider) -> Vec<String> {
    match provider {
        TlsProvider::None => Vec::new(),
        TlsProvider::DynamicOpenSsl if target.is_linux_musl() => Vec::new(),
        TlsProvider::DynamicOpenSsl | TlsProvider::StaticOpenSsl | TlsProvider::StaticMbedTls => {
            vec![
                "tls1.2".to_owned(),
                "tls1.3".to_owned(),
                "client".to_owned(),
                "server".to_owned(),
                "sni".to_owned(),
                "cert-verify".to_owned(),
            ]
        }
    }
}

/// Build a [`TargetCapabilitiesReceipt`] describing a compiled native binary.
pub fn build_capabilities_receipt(program: &str, opts: &BuildOptions) -> TargetCapabilitiesReceipt {
    let any_san = opts.sanitize || opts.tsan;
    let pie = !any_san
        && ((program == "zig" && opts.target.supports_pie())
            || (program != "zig" && cfg!(target_os = "linux")));
    let effective_provider =
        if opts.target.is_linux_musl() && opts.tls_provider == TlsProvider::DynamicOpenSsl {
            TlsProvider::None
        } else {
            opts.tls_provider
        };
    TargetCapabilitiesReceipt {
        target: opts.target.zig_triple().to_owned(),
        linker: program.to_owned(),
        libc: target_libc(opts.target).to_owned(),
        pie,
        tls_provider: effective_provider.as_str().to_owned(),
        tls_capabilities: tls_capabilities_for(opts.target, effective_provider),
    }
}

/// Compute the sibling `<out>.capabilities.json` receipt path for a compiled binary.
pub fn capabilities_receipt_path(out_bin: &Path) -> PathBuf {
    let mut os = out_bin.as_os_str().to_os_string();
    os.push(".capabilities.json");
    PathBuf::from(os)
}

/// Write `<out>.capabilities.json` beside `out_bin` and return its path.
pub fn write_capabilities_receipt(
    out_bin: &Path,
    program: &str,
    opts: &BuildOptions,
) -> Result<PathBuf, TlsTargetError> {
    let path = capabilities_receipt_path(out_bin);
    let receipt = build_capabilities_receipt(program, opts);
    std::fs::write(&path, receipt.to_json()).map_err(|e| TlsTargetError::ReceiptIo {
        path: path.clone(),
        detail: e.to_string(),
    })?;
    Ok(path)
}
