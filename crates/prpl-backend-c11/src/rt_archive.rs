//! Precompiled static runtime archive (`libprpl_rt.a`) and fast native linker driver
//! for the in-process Cranelift direct-`.o` backend.
//!
//! Compiles the minimal strict-ISO-C11 runtime ABI helper library once per
//! `(ABI version, host OS, host arch, runtime source digest)` and caches it under
//! `$XDG_CACHE_HOME/prpl/cas/rt/`. Subsequent Cranelift builds link their emitted
//! `.o` directly against this cached archive without invoking a C compiler on user code.

use prpl_backend::toolchain;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Version tag bumped whenever the Cranelift runtime C ABI changes.
const RT_ABI_VERSION: &str = "prpl-clif-rt-v1";

/// Report returned after linking a Cranelift object file with `libprpl_rt.a`.
#[derive(Debug, Clone)]
pub struct LinkReport {
    /// Linker driver invoked (e.g. `"cc -fuse-ld=lld"`, `"cc -fuse-ld=mold"`, `"cc"`, `"zig cc"`).
    pub linker: String,
    /// Size of the produced native executable in bytes.
    pub binary_bytes: u64,
    /// Path to the cached `libprpl_rt.a` linked into the executable.
    pub rt_archive: PathBuf,
}

/// Strict ISO C11 runtime ABI helpers archived into `libprpl_rt.a`.
pub const PRPL_RT_C_SRC: &str = include_str!("../c_src/rt_archive.c");

/// Compute the deterministic content-addressed digest for `libprpl_rt.a`.
pub fn rt_archive_digest() -> String {
    let mut hash = Sha256::new();
    hash.update(RT_ABI_VERSION.as_bytes());
    hash.update([0]);
    hash.update(std::env::consts::OS.as_bytes());
    hash.update([0]);
    hash.update(std::env::consts::ARCH.as_bytes());
    hash.update([0]);
    hash.update(PRPL_RT_C_SRC.as_bytes());
    format!("{:x}", hash.finalize())
}

/// Resolve the persistent runtime archive cache directory (`$XDG_CACHE_HOME/prpl/cas/rt/`).
pub fn rt_cache_dir() -> PathBuf {
    if let Ok(custom) = std::env::var(prpl_constants::CACHE_DIR_ENV)
        && !custom.is_empty()
    {
        return PathBuf::from(custom).join("cas").join("rt");
    }
    if let Ok(xdg) = std::env::var(prpl_constants::env::XDG_CACHE_HOME)
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("prpl").join("cas").join("rt");
    }
    if let Ok(home) = std::env::var(prpl_constants::env::HOME)
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".cache")
            .join("prpl")
            .join("cas")
            .join("rt");
    }
    PathBuf::from(prpl_constants::CACHE_DIR_NAME)
        .join("cas")
        .join("rt")
}

/// Return the path to the precompiled `libprpl_rt.a`, building and caching it once if missing.
pub fn ensure_rt_archive() -> Result<PathBuf, String> {
    let dir = rt_cache_dir();
    let digest = rt_archive_digest();
    let archive_path = dir.join(format!("libprpl_rt_{}.a", &digest[..16]));
    if archive_path.is_file() && fs::metadata(&archive_path).is_ok_and(|meta| meta.len() > 0) {
        return Ok(archive_path);
    }
    fs::create_dir_all(&dir).map_err(|e| {
        format!(
            prpl_diag::error_text!(rt_cache_dir_create),
            dir.display(),
            e
        )
    })?;
    build_rt_archive_to(&archive_path)?;
    Ok(archive_path)
}

/// Compile `PRPL_RT_C_SRC` and archive it into `archive_path` atomically.
pub fn build_rt_archive_to(archive_path: &Path) -> Result<(), String> {
    let tmp =
        tempfile::tempdir().map_err(|e| format!(prpl_diag::error_text!(rt_temp_dir_create), e))?;
    let c_path = tmp.path().join("prpl_rt.c");
    let obj_path = tmp.path().join("prpl_rt.o");
    let tmp_archive = tmp.path().join("libprpl_rt.a");
    fs::write(&c_path, PRPL_RT_C_SRC)
        .map_err(|e| format!(prpl_diag::error_text!(rt_write_source), e))?;

    compile_rt_object(&c_path, &obj_path)?;
    archive_rt_object(&obj_path, &tmp_archive)?;

    if let Some(parent) = archive_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                prpl_diag::error_text!(rt_archive_dir_create),
                parent.display(),
                e
            )
        })?;
    }
    let staged = archive_path.with_extension(format!("a.tmp.{}", std::process::id()));
    fs::copy(&tmp_archive, &staged).map_err(|e| {
        format!(
            prpl_diag::error_text!(rt_stage_archive),
            staged.display(),
            e
        )
    })?;
    if fs::rename(&staged, archive_path).is_err() {
        let _ = fs::remove_file(&staged);
        if !archive_path.is_file() {
            fs::copy(&tmp_archive, archive_path).map_err(|e| {
                format!(
                    prpl_diag::error_text!(rt_install_archive),
                    archive_path.display(),
                    e
                )
            })?;
        }
    }
    Ok(())
}

fn compile_rt_object(c_path: &Path, obj_path: &Path) -> Result<(), String> {
    let mut flags = vec![
        "-std=c11",
        "-O2",
        "-fPIC",
        "-fstack-protector-strong",
        "-ffunction-sections",
        "-fdata-sections",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-c",
    ];
    if cfg!(target_os = "linux") {
        flags.extend(["-ftrivial-auto-var-init=zero", "-fstack-clash-protection"]);
    }
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        flags.push("-D_FORTIFY_SOURCE=2");
    }
    for tool in ["cc", "gcc", "clang"] {
        if let Ok(mut cmd) = toolchain::command(tool) {
            let output = cmd
                .args(&flags)
                .arg(c_path)
                .arg("-o")
                .arg(obj_path)
                .output()
                .map_err(|e| format!(prpl_diag::error_text!(rt_spawn_tool), tool, e))?;
            if output.status.success() {
                return Ok(());
            }
            return Err(format!(
                prpl_diag::error_text!(rt_compile_archive),
                tool,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    let mut zig = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(rt_missing_c_compiler), e))?;
    let output = zig
        .arg("cc")
        .args(&flags)
        .arg(c_path)
        .arg("-o")
        .arg(obj_path)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(rt_spawn_tool), "zig cc", e))?;
    if !output.status.success() {
        return Err(format!(
            prpl_diag::error_text!(rt_compile_archive),
            "zig cc",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn archive_rt_object(obj_path: &Path, archive_path: &Path) -> Result<(), String> {
    for tool in ["ar", "llvm-ar"] {
        if let Ok(mut cmd) = toolchain::command(tool) {
            let output = cmd
                .args(["rcs"])
                .arg(archive_path)
                .arg(obj_path)
                .output()
                .map_err(|e| format!(prpl_diag::error_text!(rt_spawn_tool), tool, e))?;
            if output.status.success() {
                return Ok(());
            }
            return Err(format!(
                prpl_diag::error_text!(rt_archive_object),
                tool,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    let mut zig = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(rt_missing_archiver), e))?;
    let output = zig
        .args(["ar", "rcs"])
        .arg(archive_path)
        .arg(obj_path)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(rt_spawn_tool), "zig ar", e))?;
    if !output.status.success() {
        return Err(format!(
            prpl_diag::error_text!(rt_archive_object),
            "zig ar",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

/// Link a Cranelift-emitted relocatable `.o` directly with the precompiled `libprpl_rt.a`
/// into an executable binary, preferring `ld.lld` / `mold` over default host linkers.
pub fn link_cranelift_object(
    obj_path: &Path,
    rt_archive: &Path,
    out_bin: &Path,
) -> Result<LinkReport, String> {
    if let Some(parent) = out_bin.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                prpl_diag::error_text!(rt_link_output_dir),
                parent.display(),
                e
            )
        })?;
    }
    let (label, mut cmd) = select_fast_linker()?;
    cmd.arg(obj_path).arg(rt_archive).arg("-o").arg(out_bin);
    if cfg!(target_os = "linux") {
        cmd.args([
            "-Wl,--gc-sections",
            "-pie",
            "-Wl,-z,relro,-z,now",
            "-Wl,-z,noexecstack",
            "-Wl,--build-id=none",
            "-lm",
        ]);
    } else if cfg!(target_os = "macos") {
        cmd.args(["-Wl,-dead_strip", "-lm"]);
    }
    let output = cmd
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(rt_invoke_linker), label, e))?;
    if !output.status.success() {
        return Err(format!(
            prpl_diag::error_text!(rt_linker_failed),
            label,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let binary_bytes = fs::metadata(out_bin).map_or(0, |m| m.len());
    Ok(LinkReport {
        linker: label,
        binary_bytes,
        rt_archive: rt_archive.to_path_buf(),
    })
}

fn select_fast_linker() -> Result<(String, Command), String> {
    let has_lld = cfg!(target_os = "linux") && toolchain::command("ld.lld").is_ok();
    let has_mold = cfg!(target_os = "linux") && toolchain::command("mold").is_ok();
    for driver in ["clang", "cc", "gcc"] {
        if let Ok(mut cmd) = toolchain::command(driver) {
            if has_lld {
                cmd.arg("-fuse-ld=lld");
                return Ok((format!("{driver} -fuse-ld=lld"), cmd));
            }
            if has_mold {
                cmd.arg("-fuse-ld=mold");
                return Ok((format!("{driver} -fuse-ld=mold"), cmd));
            }
            return Ok((driver.to_owned(), cmd));
        }
    }
    let mut zig = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(rt_missing_linker), e))?;
    zig.arg("cc");
    Ok(("zig cc".to_owned(), zig))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_is_deterministic_hex() {
        let a = rt_archive_digest();
        let b = rt_archive_digest();
        assert_eq!(a, b);
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn build_rt_archive_produces_non_empty_archive() {
        let dir = tempfile::tempdir().expect("tempdir");
        let archive = dir.path().join("libprpl_rt.a");
        build_rt_archive_to(&archive).expect("build libprpl_rt.a");
        let bytes = fs::read(&archive).expect("read archive");
        assert!(bytes.starts_with(b"!<arch>\n"), "expected Unix ar archive");
        assert!(bytes.len() > 1024);
    }
}
