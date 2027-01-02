//! MIT `zig cc` cross-compilation driver (`Task 6.8`, `R-BLD-1`, `R-BLD-8`):
//! supports Linux/macOS/Windows × x86-64/ARM64/RISC-V 64 with deterministic
//! `SOURCE_DATE_EPOCH`, `-ffile-prefix-map`, and optional ASan+UBSan sanitizers.

use crate::tls_target::{
    TlsProvider, push_tls_compile_flags, push_tls_link_flags, validate_tls_target,
    write_capabilities_receipt,
};
use prpl_backend::toolchain;
use std::path::{Path, PathBuf};

/// Supported cross-compilation targets for standalone MIT C11 binaries (`R-BLD-1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossTarget {
    /// Host native static binary (`native-linux-musl` on Linux).
    HostNative,
    /// `x86_64-linux-musl` static ELF binary.
    LinuxX86_64,
    /// `aarch64-linux-musl` static ELF binary.
    LinuxAarch64,
    /// `arm-linux-musleabihf` (ARMv7-A hard-float) static ELF binary.
    LinuxArmv7,
    /// `riscv64-linux-musl` static ELF binary.
    LinuxRiscv64,
    /// `x86_64-linux-gnu` dynamic glibc ELF binary (supports `dlopen("libssl.so.3")`).
    LinuxGnuX86_64,
    /// `aarch64-linux-gnu` dynamic glibc ELF binary (supports `dlopen("libssl.so.3")`).
    LinuxGnuAarch64,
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
    /// `x86_64-netbsd` ELF binary.
    NetbsdX86_64,
    /// `x86_64-openbsd` ELF binary.
    OpenbsdX86_64,
}

const TARGET_ALIASES: &[(&str, CrossTarget)] = &[
    ("linux", CrossTarget::LinuxX86_64),
    ("linux-x86_64", CrossTarget::LinuxX86_64),
    ("x86_64-linux-musl", CrossTarget::LinuxX86_64),
    ("x86_64-unknown-linux-musl", CrossTarget::LinuxX86_64),
    ("linux-aarch64", CrossTarget::LinuxAarch64),
    ("linux-arm64", CrossTarget::LinuxAarch64),
    ("aarch64-linux-musl", CrossTarget::LinuxAarch64),
    ("aarch64-unknown-linux-musl", CrossTarget::LinuxAarch64),
    ("linux-armv7", CrossTarget::LinuxArmv7),
    ("armv7-linux-musleabihf", CrossTarget::LinuxArmv7),
    ("arm-linux-musleabihf", CrossTarget::LinuxArmv7),
    ("armv7-unknown-linux-musleabihf", CrossTarget::LinuxArmv7),
    ("linux-riscv64", CrossTarget::LinuxRiscv64),
    ("riscv64-linux-musl", CrossTarget::LinuxRiscv64),
    ("riscv64-unknown-linux-musl", CrossTarget::LinuxRiscv64),
    ("riscv64gc-unknown-linux-musl", CrossTarget::LinuxRiscv64),
    ("linux-gnu", CrossTarget::LinuxGnuX86_64),
    ("linux-gnu-x86_64", CrossTarget::LinuxGnuX86_64),
    ("x86_64-linux-gnu", CrossTarget::LinuxGnuX86_64),
    ("x86_64-unknown-linux-gnu", CrossTarget::LinuxGnuX86_64),
    ("linux-gnu-aarch64", CrossTarget::LinuxGnuAarch64),
    ("linux-gnu-arm64", CrossTarget::LinuxGnuAarch64),
    ("aarch64-linux-gnu", CrossTarget::LinuxGnuAarch64),
    ("aarch64-unknown-linux-gnu", CrossTarget::LinuxGnuAarch64),
    ("macos-x86_64", CrossTarget::MacosX86_64),
    ("x86_64-macos", CrossTarget::MacosX86_64),
    ("x86_64-apple-darwin", CrossTarget::MacosX86_64),
    ("macos", CrossTarget::MacosAarch64),
    ("macos-aarch64", CrossTarget::MacosAarch64),
    ("macos-arm64", CrossTarget::MacosAarch64),
    ("aarch64-macos", CrossTarget::MacosAarch64),
    ("arm64-macos", CrossTarget::MacosAarch64),
    ("aarch64-apple-darwin", CrossTarget::MacosAarch64),
    ("arm64-apple-darwin", CrossTarget::MacosAarch64),
    ("windows", CrossTarget::WindowsX86_64),
    ("windows-x86_64", CrossTarget::WindowsX86_64),
    ("x86_64-windows-gnu", CrossTarget::WindowsX86_64),
    ("x86_64-pc-windows-gnu", CrossTarget::WindowsX86_64),
    ("windows-aarch64", CrossTarget::WindowsAarch64),
    ("aarch64-windows-gnu", CrossTarget::WindowsAarch64),
    ("aarch64-pc-windows-gnu", CrossTarget::WindowsAarch64),
    ("freebsd", CrossTarget::FreebsdX86_64),
    ("freebsd-x86_64", CrossTarget::FreebsdX86_64),
    ("x86_64-freebsd", CrossTarget::FreebsdX86_64),
    ("freebsd-aarch64", CrossTarget::FreebsdAarch64),
    ("aarch64-freebsd", CrossTarget::FreebsdAarch64),
    ("netbsd", CrossTarget::NetbsdX86_64),
    ("netbsd-x86_64", CrossTarget::NetbsdX86_64),
    ("x86_64-netbsd", CrossTarget::NetbsdX86_64),
    ("openbsd", CrossTarget::OpenbsdX86_64),
    ("openbsd-x86_64", CrossTarget::OpenbsdX86_64),
    ("x86_64-openbsd", CrossTarget::OpenbsdX86_64),
];

impl CrossTarget {
    /// Parse a user-facing `--target` name or triple into a [`CrossTarget`].
    pub fn parse_native_target(s: &str) -> Option<Self> {
        TARGET_ALIASES
            .iter()
            .find(|(alias, _)| *alias == s)
            .map(|(_, target)| *target)
    }

    const fn linux_zig_triple(self) -> Option<&'static str> {
        match self {
            Self::HostNative if cfg!(target_os = "linux") => Some("native-linux-musl"),
            Self::HostNative => Some("native"),
            Self::LinuxX86_64 => Some("x86_64-linux-musl"),
            Self::LinuxAarch64 => Some("aarch64-linux-musl"),
            Self::LinuxArmv7 => Some("arm-linux-musleabihf"),
            Self::LinuxRiscv64 => Some("riscv64-linux-musl"),
            Self::LinuxGnuX86_64 => Some("x86_64-linux-gnu"),
            Self::LinuxGnuAarch64 => Some("aarch64-linux-gnu"),
            _ => None,
        }
    }

    /// Return the exact `zig cc -target <triple>` argument string.
    pub const fn zig_triple(self) -> &'static str {
        if let Some(triple) = self.linux_zig_triple() {
            return triple;
        }
        match self {
            Self::MacosX86_64 => "x86_64-macos",
            Self::MacosAarch64 => "aarch64-macos",
            Self::WindowsX86_64 => "x86_64-windows-gnu",
            Self::WindowsAarch64 => "aarch64-windows-gnu",
            Self::FreebsdX86_64 => "x86_64-freebsd",
            Self::FreebsdAarch64 => "aarch64-freebsd",
            Self::NetbsdX86_64 => "x86_64-netbsd",
            Self::OpenbsdX86_64 => "x86_64-openbsd",
            _ => "native",
        }
    }

    /// True if this target produces a Linux musl static ELF binary.
    pub const fn is_linux_musl(self) -> bool {
        matches!(
            self,
            Self::LinuxX86_64 | Self::LinuxAarch64 | Self::LinuxArmv7 | Self::LinuxRiscv64
        ) || (matches!(self, Self::HostNative) && cfg!(target_os = "linux"))
    }

    /// True if this target produces a Linux glibc dynamic ELF binary.
    pub const fn is_linux_gnu(self) -> bool {
        matches!(self, Self::LinuxGnuX86_64 | Self::LinuxGnuAarch64)
    }

    /// True if this target emits an ELF binary.
    pub const fn is_elf(self) -> bool {
        self.is_linux_musl()
            || self.is_linux_gnu()
            || matches!(
                self,
                Self::FreebsdX86_64
                    | Self::FreebsdAarch64
                    | Self::NetbsdX86_64
                    | Self::OpenbsdX86_64
            )
    }

    /// True if this target supports `-fPIE -pie` in `zig cc`.
    pub(crate) const fn supports_pie(self) -> bool {
        self.is_linux_gnu()
            || matches!(self, Self::LinuxX86_64 | Self::LinuxAarch64)
            || (matches!(self, Self::HostNative)
                && cfg!(all(
                    target_os = "linux",
                    any(target_arch = "x86_64", target_arch = "aarch64")
                )))
    }
}

/// Build options for compiling emitted ISO C11 via `zig cc`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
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
    /// Opt-in small binary build (`-Os`, section GC, strip, `R30`).
    pub small: bool,
    /// TLS runtime provider selected for native builds.
    pub tls_provider: TlsProvider,
    /// True when the compiled PRPL module requires TLS (enforces fail-closed validation).
    pub requires_tls: bool,
    /// Emit `<out>.capabilities.json` receipt beside the compiled binary.
    pub emit_capabilities: bool,
    /// Optional directory containing static TLS archives (`libssl.a`/`libcrypto.a` or `libmbedtls.a`).
    pub static_tls_lib_dir: Option<PathBuf>,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            target: CrossTarget::HostNative,
            sanitize: false,
            tsan: false,
            deterministic: true,
            opt_level: 2,
            small: false,
            tls_provider: TlsProvider::DynamicOpenSsl,
            requires_tls: false,
            emit_capabilities: false,
            static_tls_lib_dir: None,
        }
    }
}

impl BuildOptions {
    fn uses_sanitizer(&self) -> bool {
        self.sanitize || self.tsan
    }

    fn preferred_zig_key<'a>(&self, semantic: Option<&'a str>) -> Option<&'a str> {
        semantic.filter(|_| !self.uses_sanitizer())
    }

    fn validate_sanitizer_target(&self) -> Result<(), String> {
        if self.target != CrossTarget::HostNative && self.uses_sanitizer() {
            return Err(prpl_diag::error_text!(cross_sanitizer_unsupported).into());
        }
        Ok(())
    }
}

pub(crate) fn safe_compiler_path(path: &Path) -> String {
    let s = path.display().to_string();
    if s.starts_with('-') {
        format!("./{s}")
    } else {
        s
    }
}

// The preferred driver can restore a verified result without starting Zig or
// materializing the translation unit. Misses still use the full tool probe.
fn restore_zig(semantic: &str, output: &Path) -> bool {
    toolchain::command("zig")
        .and_then(|command| crate::cas_cache::tool_key(semantic, Path::new(command.get_program())))
        .is_ok_and(|key| crate::cas_cache::try_restore_cached_binary(&key, output))
}

fn maybe_write_capabilities(
    out_bin: &Path,
    program: &str,
    opts: &BuildOptions,
) -> Result<(), String> {
    if opts.emit_capabilities {
        write_capabilities_receipt(out_bin, program, opts).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn compile_and_publish(
    c_source: &str,
    out_bin: &Path,
    parent: &Path,
    opts: &BuildOptions,
    semantic: Option<String>,
) -> Result<&'static str, String> {
    let c_dir = tempfile::Builder::new()
        .prefix("prpl_c11_")
        .tempdir()
        .map_err(|e| format!(prpl_diag::error_text!(create_temp_dir), e))?;
    let c_path = c_dir.path().join("unit.prpl.c");
    std::fs::write(&c_path, c_source)
        .map_err(|e| format!(prpl_diag::error_text!(write_c11_source), e))?;

    // Keep compiler side files and failed links away from the destination.
    let stage = tempfile::tempdir_in(parent)
        .map_err(|e| format!(prpl_diag::error_text!(create_temp_dir), e))?;
    let binary = stage.path().join("program");
    let (program, args) = build_compiler_args(&c_path, &binary, opts)?;

    let mut cmd = toolchain::command(program)
        .map_err(|e| format!(prpl_diag::error_text!(spawn_program), program, e))?;
    let cas_key = semantic
        .and_then(|key| crate::cas_cache::tool_key(&key, Path::new(cmd.get_program())).ok());
    if cas_key
        .as_deref()
        .is_some_and(|key| crate::cas_cache::try_restore_cached_binary(key, out_bin))
    {
        return Ok(program);
    }
    cmd.args(&args);
    if opts.deterministic {
        cmd.env(prpl_constants::env::SOURCE_DATE_EPOCH, "0");
    }
    let status = cmd
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(spawn_program), program, e))?;
    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        return Err(format!(prpl_diag::error_text!(c11_compile), stderr));
    }
    publish_binary(&binary, out_bin, cas_key.as_deref())?;
    Ok(program)
}

/// Compile emitted ISO C11 source to a binary using MIT `zig cc` with [`BuildOptions`].
pub fn compile_c11_with_options(
    c_source: &str,
    out_bin: &Path,
    opts: &BuildOptions,
) -> Result<(), String> {
    opts.validate_sanitizer_target()?;
    validate_tls_target(opts.target, opts.tls_provider, opts.requires_tls)
        .map_err(|e| e.to_string())?;
    let parent = crate::cas_cache::output_directory(out_bin);
    std::fs::create_dir_all(parent)
        .map_err(|e| format!(prpl_diag::error_text!(create_output_dir), e))?;
    let semantic =
        crate::cas_cache::cache_dir().map(|_| crate::cas_cache::content_hash(c_source, opts));
    let program = if opts
        .preferred_zig_key(semantic.as_deref())
        .is_some_and(|key| restore_zig(key, out_bin))
    {
        "zig"
    } else {
        compile_and_publish(c_source, out_bin, parent, opts, semantic)?
    };
    maybe_write_capabilities(out_bin, program, opts)
}

pub(crate) fn publish_binary(
    binary: &Path,
    output: &Path,
    key: Option<&str>,
) -> Result<(), String> {
    let error = |e| format!(prpl_diag::error_text!(publish_binary), e);
    let meta = std::fs::symlink_metadata(binary).map_err(error)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(prpl_diag::error_text!(missing_link_output).into());
    }
    if let Some(key) = key {
        crate::cas_cache::store_cached_binary(key, binary);
    }
    std::fs::rename(binary, output).map_err(error)
}

/// Construct deterministic compiler command + argument list for inspection or execution.
pub fn build_compiler_args(
    c_path: &Path,
    out_bin: &Path,
    opts: &BuildOptions,
) -> Result<(&'static str, Vec<String>), String> {
    build_compiler_args_with_zig(c_path, out_bin, opts, has_tool("zig", &["version"]))
}

fn build_compiler_args_with_zig(
    c_path: &Path,
    out_bin: &Path,
    opts: &BuildOptions,
    zig_available: bool,
) -> Result<(&'static str, Vec<String>), String> {
    let (program, mut args) = driver_flags_with_zig(c_path, opts, zig_available)?;
    args.extend([
        safe_compiler_path(c_path),
        "-o".into(),
        safe_compiler_path(out_bin),
        "-lm".into(),
    ]);
    if opts.target.is_linux_musl() || opts.target.is_linux_gnu() {
        args.push("-ldl".into());
    }
    if matches!(
        opts.target,
        CrossTarget::WindowsX86_64 | CrossTarget::WindowsAarch64
    ) {
        args.push("-lbcrypt".into());
    }
    push_tls_link_flags(
        &mut args,
        opts.tls_provider,
        opts.static_tls_lib_dir.as_deref(),
    );
    Ok((program, args))
}

fn push_opt_and_small_flags(
    program: &str,
    args: &mut Vec<String>,
    opts: &BuildOptions,
    any_san: bool,
) {
    let opt_flag = if opts.small && !any_san {
        if program == "zig" { "-Oz" } else { "-Os" }.to_owned()
    } else {
        format!("-O{}", opts.opt_level.min(3))
    };
    args.extend([
        "-std=c11".into(),
        opt_flag,
        "-ffp-contract=off".into(),
        "-Wall".into(),
        "-Wextra".into(),
        "-Wno-unused-function".into(),
    ]);
    if program == "zig" && opts.opt_level >= 3 && !opts.small && !any_san {
        args.extend(["-mllvm".into(), "-inline-threshold=125".into()]);
    }
    if program != "zig" && !cfg!(windows) {
        args.push("-pipe".into());
    }
    push_small_section_flags(program, args, opts, any_san);
}

fn push_small_section_flags(
    program: &str,
    args: &mut Vec<String>,
    opts: &BuildOptions,
    any_san: bool,
) {
    let stripped_musl = program == "zig" && opts.target.is_linux_musl();
    let release = stripped_musl && opts.opt_level >= 3;
    if any_san || !(opts.small || release) {
        return;
    }
    // PRPL faults use explicit guards. Stripped static executables need no system unwind tables.
    args.extend([
        "-g0".into(),
        "-fno-asynchronous-unwind-tables".into(),
        "-fno-unwind-tables".into(),
    ]);
    if stripped_musl {
        return; // compiler_for already enables section GC and stripping.
    }
    args.extend(["-ffunction-sections".into(), "-fdata-sections".into()]);
    if !matches!(
        opts.target,
        CrossTarget::MacosX86_64 | CrossTarget::MacosAarch64
    ) {
        args.extend(["-Wl,--gc-sections".into(), "-Wl,-s".into()]);
    }
}

fn push_hardening_flags(program: &str, args: &mut Vec<String>, opts: &BuildOptions, any_san: bool) {
    if any_san {
        return;
    }
    args.push("-fstack-protector-strong".into());
    if program == "zig" || cfg!(target_os = "linux") {
        args.push("-ftrivial-auto-var-init=zero".into());
    }
    if opts.target.is_linux_musl() || opts.target.is_linux_gnu() {
        args.push("-fstack-clash-protection".into());
    }
    if program != "zig" && cfg!(all(target_os = "linux", target_env = "gnu")) && opts.opt_level >= 1
    {
        args.push("-D_FORTIFY_SOURCE=2".into());
    }
    if opts.target.is_elf() {
        args.extend(["-Wl,-z,relro,-z,now".into(), "-Wl,-z,noexecstack".into()]);
    }
    if (program == "zig" && opts.target.supports_pie())
        || (program != "zig" && cfg!(target_os = "linux"))
    {
        args.extend(["-fPIE".into(), "-pie".into()]);
    }
}

pub(crate) fn driver_flags(
    c_path: &Path,
    opts: &BuildOptions,
) -> Result<(&'static str, Vec<String>), String> {
    driver_flags_with_zig(c_path, opts, has_tool("zig", &["version"]))
}

fn driver_flags_with_zig(
    c_path: &Path,
    opts: &BuildOptions,
    zig_available: bool,
) -> Result<(&'static str, Vec<String>), String> {
    let any_san = opts.uses_sanitizer();
    let (program, mut args) = compiler_for_with_zig(opts, zig_available)?;
    push_opt_and_small_flags(program, &mut args, opts, any_san);
    push_hardening_flags(program, &mut args, opts, any_san);
    push_tls_compile_flags(&mut args, opts.tls_provider);
    if cfg!(test) || any_san {
        args.push("-Werror".into());
    }
    if opts.opt_level >= 3 {
        args.push("-fno-math-errno".into());
    }

    if opts.tsan {
        args.extend(["-fsanitize=thread".into(), "-fno-omit-frame-pointer".into()]);
    } else if opts.sanitize {
        args.extend([
            "-fsanitize=address,undefined".into(),
            "-fno-omit-frame-pointer".into(),
        ]);
    }
    if any_san {
        args.push("-fno-sanitize-recover=all".into());
        if cfg!(target_os = "linux") {
            args.extend(["-fno-pie".into(), "-no-pie".into()]);
        }
    }
    if opts.deterministic {
        let dir = c_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .display()
            .to_string();
        args.push(format!("-ffile-prefix-map={dir}=/prpl"));
        args.push(format!("-fdebug-prefix-map={dir}=/prpl"));
        if matches!(
            opts.target,
            CrossTarget::MacosX86_64 | CrossTarget::MacosAarch64
        ) {
            // Mach-O debug maps contain the Zig cache object name and modification time.
            args.push("-g0".into());
        }
        if opts.target.is_elf() && !any_san {
            args.push("-Wl,--build-id=none".into());
        }
    }

    if !matches!(
        opts.target,
        CrossTarget::WindowsX86_64 | CrossTarget::WindowsAarch64
    ) {
        args.push("-pthread".into());
    }
    push_fast_linker_flag(program, any_san, &mut args);
    Ok((program, args))
}

fn push_fast_linker_flag(program: &str, any_san: bool, args: &mut Vec<String>) {
    if !cfg!(target_os = "linux") || program == "zig" || any_san {
        return;
    }
    if has_tool("mold", &["--version"]) {
        args.extend([
            "-fuse-ld=mold".into(),
            "-Wl,-z,keep-text-section-prefix".into(),
        ]);
    } else if has_tool("ld.lld", &["--version"]) {
        args.extend([
            "-fuse-ld=lld".into(),
            "-Wl,-z,keep-text-section-prefix".into(),
        ]);
    }
}

fn zig_driver_args(target: CrossTarget) -> Vec<String> {
    let mut args = vec!["cc".into(), "-target".into(), target.zig_triple().into()];
    if target == CrossTarget::LinuxArmv7 {
        args.push("-mcpu=generic+v7a".into());
    }
    if target.is_linux_musl() {
        args.extend([
            "-static".into(),
            "-ffunction-sections".into(),
            "-fdata-sections".into(),
            "-Wl,--gc-sections".into(),
            "-Wl,-s".into(),
        ]);
    } else if target.is_linux_gnu()
        || (cfg!(target_os = "linux") && target == CrossTarget::HostNative)
    {
        args.extend([
            "-ffunction-sections".into(),
            "-fdata-sections".into(),
            "-Wl,--gc-sections".into(),
        ]);
    }
    args
}

fn is_current_linux_gnu_host(target: CrossTarget) -> bool {
    (cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && target == CrossTarget::LinuxGnuX86_64)
        || (cfg!(all(target_os = "linux", target_arch = "aarch64"))
            && target == CrossTarget::LinuxGnuAarch64)
}

fn compiler_for_with_zig(
    opts: &BuildOptions,
    zig_available: bool,
) -> Result<(&'static str, Vec<String>), String> {
    if opts.uses_sanitizer() {
        opts.validate_sanitizer_target()?;
    } else if zig_available {
        return Ok(("zig", zig_driver_args(opts.target)));
    } else if opts.target != CrossTarget::HostNative && !is_current_linux_gnu_host(opts.target) {
        return Err(prpl_diag::error_text!(cross_compiler_missing).into());
    }
    let program = ["gcc", "clang", "cc"]
        .into_iter()
        .find(|name| has_tool(name, &["--version"]))
        .ok_or_else(|| prpl_diag::error_text!(c_compiler_missing).to_owned())?;
    Ok((program, Vec::new()))
}

pub(crate) fn has_tool(name: &'static str, probe_args: &[&str]) -> bool {
    toolchain::command(name)
        .and_then(|mut cmd| cmd.args(probe_args).output())
        .is_ok_and(|o| o.status.success())
}

#[cfg(test)]
mod cross_pthread_tests {
    use super::*;

    #[test]
    fn sanitizer_builds_always_require_a_host_compiler() {
        for (sanitize, tsan, key) in [
            (false, false, Some("source")),
            (true, false, None),
            (false, true, None),
            (true, true, None),
        ] {
            let opts = BuildOptions {
                sanitize,
                tsan,
                ..BuildOptions::default()
            };
            assert_eq!(opts.uses_sanitizer(), key.is_none());
            assert_eq!(opts.preferred_zig_key(Some("source")), key);
            assert_eq!(opts.preferred_zig_key(None), None);
        }
    }

    #[test]
    fn static_cross_build_uses_zig_and_never_the_host_fallback() {
        let opts = BuildOptions {
            target: CrossTarget::LinuxAarch64,
            ..BuildOptions::default()
        };
        let driver = compiler_for_with_zig(&opts, has_tool("zig", &["version"]));
        if has_tool("zig", &["version"]) {
            let (program, flags) = driver.unwrap();
            assert_eq!(program, "zig");
            assert_eq!(&flags[..3], ["cc", "-target", "aarch64-linux-musl"]);
        } else {
            assert_eq!(
                driver.unwrap_err(),
                prpl_diag::error_text!(cross_compiler_missing)
            );
        }
    }

    #[test]
    fn suppress_unwind_tables_only_for_small_or_stripped_release_builds() {
        for (program, level, small, sanitized, omit) in [
            ("zig", 3, false, false, true),
            ("zig", 2, false, false, false),
            ("zig", 2, true, false, true),
            ("zig", 3, false, true, false),
            ("zig", 3, true, true, false),
            ("cc", 3, false, false, false),
        ] {
            let opts = BuildOptions {
                target: CrossTarget::LinuxX86_64,
                opt_level: level,
                small,
                ..BuildOptions::default()
            };
            let mut args = Vec::new();
            push_opt_and_small_flags(program, &mut args, &opts, sanitized);
            for flag in [
                "-g0",
                "-fno-unwind-tables",
                "-fno-asynchronous-unwind-tables",
            ] {
                assert_eq!(args.iter().any(|arg| arg == flag), omit, "{args:?}");
            }
        }
    }

    #[test]
    fn small_flags_do_not_duplicate_the_static_driver_or_strip_sanitizers() {
        for (sanitize, tsan) in [(false, false), (true, false), (false, true), (true, true)] {
            let opts = BuildOptions {
                sanitize,
                tsan,
                small: true,
                target: CrossTarget::LinuxX86_64,
                ..BuildOptions::default()
            };
            assert_eq!(opts.uses_sanitizer(), sanitize || tsan);
            for (driver, needs_sections) in [("cc", !sanitize && !tsan), ("zig", false)] {
                let mut args = Vec::new();
                push_opt_and_small_flags(driver, &mut args, &opts, opts.uses_sanitizer());
                for flag in [
                    "-ffunction-sections",
                    "-fdata-sections",
                    "-Wl,--gc-sections",
                    "-Wl,-s",
                ] {
                    assert_eq!(
                        args.iter().filter(|arg| *arg == flag).count(),
                        usize::from(needs_sections),
                        "{args:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn failed_link_and_repair() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("hello.exe");
        let opts = BuildOptions::default();
        let bad = "extern int absent(void); int main(void) { return absent(); }";
        assert!(compile_c11_with_options(bad, &path, &opts).is_err());
        assert_eq!(std::fs::read_dir(tmp.path())?.count(), 0);
        std::fs::write(&path, b"previous")?;
        assert!(compile_c11_with_options(bad, &path, &opts).is_err());
        assert_eq!(std::fs::read(&path)?, b"previous");
        compile_c11_with_options("int main(void) { return 23; }", &path, &opts)?;
        assert_eq!(std::fs::read_dir(tmp.path())?.count(), 1);
        assert_eq!(std::process::Command::new(&path).status()?.code(), Some(23));
        Ok(())
    }

    #[test]
    fn invalid_link_output_is_never_installed() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("previous");
        let stage = tmp.path().join("stage");
        std::fs::write(&path, b"previous")?;
        assert!(publish_binary(&stage, &path, None).is_err());
        std::fs::write(&stage, [])?;
        assert!(publish_binary(&stage, &path, None).is_err());
        #[cfg(unix)]
        {
            std::fs::remove_file(&stage)?;
            std::os::unix::fs::symlink(&path, &stage)?;
            assert!(publish_binary(&stage, &path, None).is_err());
        }
        assert_eq!(std::fs::read(&path)?, b"previous");
        Ok(())
    }

    #[test]
    fn test_build_compiler_args_pthread_matrix() {
        let c_path = Path::new("test_prpl.c");
        let out_bin = Path::new("test_prpl");

        let opts_native = BuildOptions::default();
        let (_, args_native) =
            build_compiler_args(c_path, out_bin, &opts_native).expect("native args");
        assert_eq!(
            args_native
                .iter()
                .filter(|a| a.as_str() == "-pthread")
                .count(),
            1
        );

        assert_eq!(
            args_native.iter().any(|a| a == "-ldl"),
            cfg!(target_os = "linux")
        );
        assert!(args_native.iter().any(|a| a == "-Werror"));
        let target = BuildOptions {
            target: CrossTarget::LinuxAarch64,
            ..BuildOptions::default()
        };
        let (linux_prog, linux) =
            build_compiler_args_with_zig(c_path, out_bin, &target, true).expect("linux args");
        assert_eq!(linux_prog, "zig");
        assert!(linux.iter().any(|a| a == "-ldl"));
        assert_eq!(
            build_compiler_args_with_zig(c_path, out_bin, &target, false).unwrap_err(),
            prpl_diag::error_text!(cross_compiler_missing)
        );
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
        let (win_prog, args_win) =
            build_compiler_args_with_zig(c_path, out_bin, &opts_win, true).expect("windows args");
        assert_eq!(win_prog, "zig");
        assert!(!args_win.iter().any(|a| a == "-pthread"));
        assert!(!args_win.iter().any(|a| a == "-ldl"));
        assert_eq!(
            build_compiler_args_with_zig(c_path, out_bin, &opts_win, false).unwrap_err(),
            prpl_diag::error_text!(cross_compiler_missing)
        );
    }

    const NATIVE_TARGET_CASES: &[(&str, CrossTarget, &str, bool)] = &[
        (
            "x86_64-linux-musl",
            CrossTarget::LinuxX86_64,
            "x86_64-linux-musl",
            true,
        ),
        (
            "aarch64-linux-musl",
            CrossTarget::LinuxAarch64,
            "aarch64-linux-musl",
            true,
        ),
        (
            "armv7-linux-musleabihf",
            CrossTarget::LinuxArmv7,
            "arm-linux-musleabihf",
            true,
        ),
        (
            "arm-linux-musleabihf",
            CrossTarget::LinuxArmv7,
            "arm-linux-musleabihf",
            true,
        ),
        (
            "riscv64-linux-musl",
            CrossTarget::LinuxRiscv64,
            "riscv64-linux-musl",
            true,
        ),
        (
            "x86_64-freebsd",
            CrossTarget::FreebsdX86_64,
            "x86_64-freebsd",
            false,
        ),
        (
            "aarch64-freebsd",
            CrossTarget::FreebsdAarch64,
            "aarch64-freebsd",
            false,
        ),
        (
            "x86_64-netbsd",
            CrossTarget::NetbsdX86_64,
            "x86_64-netbsd",
            false,
        ),
        (
            "x86_64-openbsd",
            CrossTarget::OpenbsdX86_64,
            "x86_64-openbsd",
            false,
        ),
        (
            "x86_64-windows-gnu",
            CrossTarget::WindowsX86_64,
            "x86_64-windows-gnu",
            false,
        ),
        (
            "aarch64-windows-gnu",
            CrossTarget::WindowsAarch64,
            "aarch64-windows-gnu",
            false,
        ),
        (
            "aarch64-macos",
            CrossTarget::MacosAarch64,
            "aarch64-macos",
            false,
        ),
        (
            "x86_64-macos",
            CrossTarget::MacosX86_64,
            "x86_64-macos",
            false,
        ),
    ];

    #[test]
    fn parse_native_target_covers_linux_bsd_windows_and_apple_triples() {
        for &(input, expected, triple, musl) in NATIVE_TARGET_CASES {
            let parsed = CrossTarget::parse_native_target(input);
            assert_eq!(parsed, Some(expected), "failed for {input}");
            assert_eq!(expected.zig_triple(), triple);
            assert_eq!(expected.is_linux_musl(), musl);
        }
        assert_eq!(CrossTarget::parse_native_target("invalid-unknown-os"), None);
    }

    #[test]
    fn armv7_musl_target_sets_v7a_cpu_and_static_dl_flags() {
        let opts = BuildOptions {
            target: CrossTarget::LinuxArmv7,
            ..BuildOptions::default()
        };
        let (program, args) =
            build_compiler_args_with_zig(Path::new("unit.c"), Path::new("unit"), &opts, true)
                .expect("armv7 args");
        assert_eq!(program, "zig");
        assert!(args.iter().any(|a| a == "arm-linux-musleabihf"));
        assert!(args.iter().any(|a| a == "-mcpu=generic+v7a"));
        assert!(args.iter().any(|a| a == "-static"));
        assert!(args.iter().any(|a| a == "-ldl"));
        assert_eq!(
            build_compiler_args_with_zig(Path::new("unit.c"), Path::new("unit"), &opts, false)
                .unwrap_err(),
            prpl_diag::error_text!(cross_compiler_missing)
        );
    }
}

#[cfg(test)]
#[path = "cross_tests.rs"]
mod extra_tests;
