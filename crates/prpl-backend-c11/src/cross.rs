//! MIT `zig cc` cross-compilation driver (`Task 6.8`, `R-BLD-1`, `R-BLD-8`):
//! supports Linux/macOS/Windows × x86-64/ARM64/RISC-V 64 with deterministic
//! `SOURCE_DATE_EPOCH`, `-ffile-prefix-map`, and optional ASan+UBSan sanitizers.

use std::path::Path;
use std::process::Command;

/// Supported cross-compilation targets for standalone MIT C11 binaries (`R-BLD-1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossTarget {
    /// Host native static binary (`native-linux-musl` on Linux).
    HostNative,
    /// `x86_64-linux-musl` static ELF binary.
    LinuxX86_64,
    /// `aarch64-linux-musl` static ELF binary.
    LinuxAarch64,
    /// `riscv64-linux-musl` static ELF binary.
    LinuxRiscv64,
    /// `x86_64-macos` Mach-O binary.
    MacosX86_64,
    /// `aarch64-macos` Mach-O binary.
    MacosAarch64,
    /// `x86_64-windows-gnu` PE binary.
    WindowsX86_64,
    /// `aarch64-windows-gnu` PE binary.
    WindowsAarch64,
    /// `x86_64-freebsd` ELF binary.
    FreebsdX86_64,
    /// `aarch64-freebsd` ELF binary.
    FreebsdAarch64,
    /// `x86_64-openbsd` ELF binary.
    OpenbsdX86_64,
}

impl CrossTarget {
    /// Parse a user-facing `--target` name or triple into a [`CrossTarget`].
    pub fn parse_native_target(s: &str) -> Option<Self> {
        match s {
            "linux" | "linux-x86_64" | "x86_64-linux-musl" | "x86_64-unknown-linux-musl" => {
                Some(Self::LinuxX86_64)
            }
            "linux-aarch64" | "aarch64-linux-musl" | "aarch64-unknown-linux-musl" => {
                Some(Self::LinuxAarch64)
            }
            "linux-riscv64" | "riscv64-linux-musl" => Some(Self::LinuxRiscv64),
            "macos-x86_64" | "x86_64-macos" | "x86_64-apple-darwin" => Some(Self::MacosX86_64),
            "macos" | "macos-aarch64" | "aarch64-macos" | "aarch64-apple-darwin" => {
                Some(Self::MacosAarch64)
            }
            "windows" | "windows-x86_64" | "x86_64-windows-gnu" | "x86_64-pc-windows-gnu" => {
                Some(Self::WindowsX86_64)
            }
            "windows-aarch64" | "aarch64-windows-gnu" => Some(Self::WindowsAarch64),
            "freebsd" | "freebsd-x86_64" | "x86_64-freebsd" => Some(Self::FreebsdX86_64),
            "freebsd-aarch64" | "aarch64-freebsd" => Some(Self::FreebsdAarch64),
            "openbsd" | "openbsd-x86_64" | "x86_64-openbsd" => Some(Self::OpenbsdX86_64),
            _ => None,
        }
    }

    /// Return the exact `zig cc -target <triple>` argument string.
    pub const fn zig_triple(self) -> &'static str {
        match self {
            Self::HostNative => {
                if cfg!(target_os = "linux") {
                    "native-linux-musl"
                } else {
                    "native"
                }
            }
            Self::LinuxX86_64 => "x86_64-linux-musl",
            Self::LinuxAarch64 => "aarch64-linux-musl",
            Self::LinuxRiscv64 => "riscv64-linux-musl",
            Self::MacosX86_64 => "x86_64-macos",
            Self::MacosAarch64 => "aarch64-macos",
            Self::WindowsX86_64 => "x86_64-windows-gnu",
            Self::WindowsAarch64 => "aarch64-windows-gnu",
            Self::FreebsdX86_64 => "x86_64-freebsd",
            Self::FreebsdAarch64 => "aarch64-freebsd",
            Self::OpenbsdX86_64 => "x86_64-openbsd",
        }
    }

    /// True if this target produces a Linux musl static ELF binary.
    pub const fn is_linux_musl(self) -> bool {
        matches!(
            self,
            Self::LinuxX86_64 | Self::LinuxAarch64 | Self::LinuxRiscv64
        ) || (matches!(self, Self::HostNative) && cfg!(target_os = "linux"))
    }
}

/// Build options for compiling emitted ISO C11 via `zig cc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOptions {
    /// Target platform triple.
    pub target: CrossTarget,
    /// Enable `AddressSanitizer` + `UndefinedBehaviorSanitizer` (`-fsanitize=address,undefined`).
    pub sanitize: bool,
    /// Enable `ThreadSanitizer` (`-fsanitize=thread -pthread`) for concurrent `cap` verification.
    pub tsan: bool,
    /// Enforce bit-for-bit reproducible builds (`SOURCE_DATE_EPOCH=0`, prefix maps, no build-id).
    pub deterministic: bool,
    /// Optimization level (`0`, `1`, `2`, `3`).
    pub opt_level: u8,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            target: CrossTarget::HostNative,
            sanitize: false,
            tsan: false,
            deterministic: true,
            opt_level: 2,
        }
    }
}

fn safe_compiler_path(path: &Path) -> String {
    let s = path.display().to_string();
    if s.starts_with('-') {
        format!("./{s}")
    } else {
        s
    }
}

/// Compile emitted ISO C11 source to a binary using MIT `zig cc` with [`BuildOptions`].
pub fn compile_c11_with_options(
    c_source: &str,
    out_bin: &Path,
    opts: &BuildOptions,
) -> Result<(), String> {
    let parent = out_bin.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| format!("create output dir: {e}"))?;
    let cas_key = crate::cas_cache::content_hash(c_source, opts);
    if crate::cas_cache::try_restore_cached_binary(&cas_key, out_bin) {
        return Ok(());
    }
    let c_dir = tempfile::Builder::new()
        .prefix("prpl_c11_")
        .tempdir()
        .map_err(|e| format!("create private temp dir: {e}"))?;
    let c_path = c_dir.path().join("unit.prpl.c");
    std::fs::write(&c_path, c_source).map_err(|e| format!("write C11 source: {e}"))?;

    let (program, args) = build_compiler_args(&c_path, out_bin, opts)?;

    let mut cmd = Command::new(program);
    cmd.args(&args);
    if opts.deterministic {
        cmd.env("SOURCE_DATE_EPOCH", "0");
    }
    let status = cmd.output().map_err(|e| format!("spawn {program}: {e}"))?;

    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        return Err(format!("C11 compile failed:\n{stderr}"));
    }
    crate::cas_cache::store_cached_binary(&cas_key, out_bin);
    Ok(())
}

/// Construct deterministic compiler command + argument list for inspection or execution.
pub fn build_compiler_args(
    c_path: &Path,
    out_bin: &Path,
    opts: &BuildOptions,
) -> Result<(&'static str, Vec<String>), String> {
    let use_zig = has_tool("zig", &["version"]);
    let any_san = opts.sanitize || opts.tsan;
    let (program, mut args): (&str, Vec<String>) = if use_zig {
        let mut zig_args = vec!["cc".into()];
        if !any_san {
            zig_args.extend(["-target".into(), opts.target.zig_triple().into()]);
            if opts.target.is_linux_musl() {
                zig_args.extend([
                    "-static".into(),
                    "-ffunction-sections".into(),
                    "-fdata-sections".into(),
                    "-Wl,--gc-sections".into(),
                    "-Wl,-s".into(),
                ]);
            }
        }
        ("zig", zig_args)
    } else if has_tool("gcc", &["--version"]) {
        if opts.target != CrossTarget::HostNative {
            return Err("cross-compilation requires 'zig' on PATH".into());
        }
        ("gcc", Vec::new())
    } else if has_tool("clang", &["--version"]) {
        if opts.target != CrossTarget::HostNative {
            return Err("cross-compilation requires 'zig' on PATH".into());
        }
        ("clang", Vec::new())
    } else if has_tool("cc", &["--version"]) {
        if opts.target != CrossTarget::HostNative {
            return Err("cross-compilation requires 'zig' on PATH".into());
        }
        ("cc", Vec::new())
    } else {
        return Err("neither 'zig', 'gcc', 'clang', nor 'cc' found on PATH".into());
    };

    let opt_flag = format!("-O{}", opts.opt_level.min(3));
    args.extend([
        "-std=c11".into(),
        opt_flag,
        "-Wall".into(),
        "-Wextra".into(),
        "-Werror".into(),
        "-Wno-unused-function".into(),
    ]);

    if opts.tsan {
        args.extend([
            "-fsanitize=thread".into(),
            "-fno-omit-frame-pointer".into(),
            "-pthread".into(),
        ]);
    } else if opts.sanitize {
        args.extend([
            "-fsanitize=address,undefined".into(),
            "-fno-omit-frame-pointer".into(),
        ]);
    }
    if opts.deterministic {
        let dir = c_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .display()
            .to_string();
        args.push(format!("-ffile-prefix-map={dir}=/prpl"));
        args.push(format!("-fdebug-prefix-map={dir}=/prpl"));
        if opts.target.is_linux_musl() && !any_san {
            args.push("-Wl,--build-id=none".into());
        }
    }

    args.extend([
        safe_compiler_path(c_path),
        "-o".into(),
        safe_compiler_path(out_bin),
        "-lm".into(),
    ]);
    if !matches!(opts.target, CrossTarget::WindowsX86_64) && !opts.tsan {
        args.push("-pthread".into());
    }
    Ok((program, args))
}

pub(crate) fn has_tool(name: &str, probe_args: &[&str]) -> bool {
    Command::new(name)
        .args(probe_args)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(test)]
mod cross_pthread_tests {
    use super::*;

    #[test]
    fn test_build_compiler_args_pthread_matrix() {
        let c_path = Path::new("/tmp/test_prpl.c");
        let out_bin = Path::new("/tmp/test_prpl");

        let opts_native = BuildOptions::default();
        let (_, args_native) =
            build_compiler_args(c_path, out_bin, &opts_native).expect("native args");
        assert!(args_native.iter().any(|a| a == "-pthread"));

        let opts_tsan = BuildOptions {
            tsan: true,
            ..BuildOptions::default()
        };
        let (_, args_tsan) = build_compiler_args(c_path, out_bin, &opts_tsan).expect("tsan args");
        assert_eq!(
            args_tsan
                .iter()
                .filter(|a| a.as_str() == "-pthread")
                .count(),
            1,
            "tsan already adds -pthread once; must not duplicate"
        );

        let opts_win = BuildOptions {
            target: CrossTarget::WindowsX86_64,
            ..BuildOptions::default()
        };
        if let Ok((_, args_win)) = build_compiler_args(c_path, out_bin, &opts_win) {
            assert!(!args_win.iter().any(|a| a == "-pthread"));
        }
    }
}
