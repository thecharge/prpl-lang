//! Content-addressed `.o` object file cache with atomic publication and SHA-256 verification.
//!
//! Honors `PRPL_NO_CACHE=1` (bypass) and `PRPL_OBJ_CACHE` (explicit object cache root),
//! falling back to the private native CAS directory (`$PRPL_CACHE_DIR/cas`,
//! `$XDG_CACHE_HOME/prpl/cas`, or `$HOME/.cache/prpl/cas`).

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Environment variable overriding the object cache directory.
pub const OBJ_CACHE_ENV: &str = prpl_constants::env::OBJ_CACHE;

/// Resolve the active object cache directory, returning `None` when caching is disabled.
pub fn object_cache_dir() -> Option<PathBuf> {
    if std::env::var(prpl_constants::env::NO_CACHE).ok().as_deref() == Some("1") {
        return None;
    }
    if let Ok(custom) = std::env::var(OBJ_CACHE_ENV)
        && !custom.is_empty()
    {
        return Some(PathBuf::from(custom));
    }
    super::cache_dir()
}

fn normalize_cflag(flag: &str) -> &str {
    if flag.starts_with("-ffile-prefix-map=") && flag.ends_with("=/prpl") {
        "-ffile-prefix-map=<dir>=/prpl"
    } else if flag.starts_with("-fdebug-prefix-map=") && flag.ends_with("=/prpl") {
        "-fdebug-prefix-map=<dir>=/prpl"
    } else {
        flag
    }
}

/// Compute a deterministic SHA-256 digest over header dependency paths and contents.
pub fn hash_header_deps(headers: &[&Path]) -> io::Result<String> {
    let mut entries: Vec<(String, &Path)> = headers
        .iter()
        .map(|p| {
            let name = p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            (name, *p)
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    let mut hash = Sha256::new();
    hash.update(b"prpl-hdr-deps-v1\0");
    for (name, path) in entries {
        hash.update(name.as_bytes());
        hash.update([0]);
        let mut file = fs::File::open(path)?;
        io::copy(&mut file, &mut hash)?;
        hash.update([0]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Compute the deterministic content-addressed key for a C11 translation unit `.o` file.
pub fn object_key(
    source: &str,
    header_deps_sha256: &str,
    cflags: &[String],
    target_triple: &str,
    compiler: &Path,
) -> io::Result<String> {
    let mut sorted: Vec<&str> = cflags.iter().map(|f| normalize_cflag(f)).collect();
    sorted.sort_unstable();
    let source_sha = format!("{:x}", Sha256::digest(source.as_bytes()));
    let mut hash = Sha256::new();
    hash.update(b"prpl-obj-cache-v1\0");
    hash.update(super::compiler_digest().as_bytes());
    hash.update([0]);
    hash.update(target_triple.as_bytes());
    hash.update([0]);
    for flag in sorted {
        hash.update(flag.as_bytes());
        hash.update([0]);
    }
    hash.update([0]);
    hash.update(source_sha.as_bytes());
    hash.update([0]);
    hash.update(header_deps_sha256.as_bytes());
    let semantic = format!("{:x}", hash.finalize());
    super::tool_key(&semantic, compiler)
}

fn object_cache_entry(hash: &str) -> Option<(PathBuf, PathBuf)> {
    if hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let dir = object_cache_dir()?;
    Some((
        dir.join(format!("{hash}.o")),
        dir.join(format!("{hash}.o.sha256")),
    ))
}

/// Restore a verified `.o` object from the content-addressed object cache.
pub fn restore_object(hash: &str, out_obj: &Path) -> bool {
    let Some((entry, checksum)) = object_cache_entry(hash) else {
        return false;
    };
    super::checked_copy(&entry, &checksum, out_obj, false).is_ok()
}

/// Atomically store a compiled `.o` object and its SHA-256 receipt in the object cache.
pub fn store_object(hash: &str, built_obj: &Path) -> io::Result<()> {
    let Some((entry, checksum)) = object_cache_entry(hash) else {
        return Ok(());
    };
    let Some(dir) = entry.parent().filter(|dir| super::ensure_private_dir(dir)) else {
        return Ok(());
    };
    let mut source = fs::File::open(built_obj)?;
    let mut copy = tempfile::NamedTempFile::new_in(dir)?;
    io::copy(&mut source, &mut copy)?;
    let mut digest = Sha256::new();
    let mut reader = fs::File::open(copy.path())?;
    io::copy(&mut reader, &mut digest)?;
    let mut receipt = tempfile::NamedTempFile::new_in(dir)?;
    write!(receipt, "{:x}", digest.finalize())?;
    copy.persist(&entry)?;
    receipt.persist(checksum)?;
    Ok(())
}

/// Compile a standalone C11 source file to an object file with content-addressed caching.
///
/// Returns `Ok(true)` on a verified cache hit and `Ok(false)` when compiled fresh.
pub fn compile_c_object_cached(
    source_path: &Path,
    header_deps: &[&Path],
    compiler: &Path,
    cflags: &[String],
    target_triple: &str,
    out_obj: &Path,
) -> Result<bool, String> {
    let source = fs::read_to_string(source_path)
        .map_err(|e| format!(prpl_diag::error_text!(write_c11_source), e))?;
    let hdr_sha = hash_header_deps(header_deps)
        .map_err(|e| format!(prpl_diag::error_text!(write_c11_source), e))?;
    let key = object_key(&source, &hdr_sha, cflags, target_triple, compiler)
        .map_err(|e| format!(prpl_diag::error_text!(write_c11_source), e))?;
    let parent = super::output_directory(out_obj);
    fs::create_dir_all(parent)
        .map_err(|e| format!(prpl_diag::error_text!(create_output_dir), e))?;
    if restore_object(&key, out_obj) {
        return Ok(true);
    }
    let staged = tempfile::tempdir_in(parent)
        .map_err(|e| format!(prpl_diag::error_text!(create_temp_dir), e))?;
    let tmp_obj = staged.path().join("unit.o");
    let output = Command::new(compiler)
        .args(cflags)
        .arg("-c")
        .arg(source_path)
        .arg("-o")
        .arg(&tmp_obj)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(spawn_program), compiler.display(), e))?;
    if !output.status.success() {
        return Err(format!(
            prpl_diag::error_text!(c11_compile),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let _ = store_object(&key, &tmp_obj);
    fs::rename(&tmp_obj, out_obj)
        .map_err(|e| format!(prpl_diag::error_text!(publish_binary), e))?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_key_tracks_cflags_order_prefix_maps_headers_and_target() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let cc = dir.path().join("cc");
        let hdr = dir.path().join("hdr.h");
        fs::write(&cc, b"compiler-v1")?;
        fs::write(&hdr, b"#define X 1\n")?;
        let hdr_sha = hash_header_deps(&[hdr.as_path()])?;
        let flags_a = vec![
            "-O3".to_owned(),
            "-ffile-prefix-map=/tmp/a=/prpl".to_owned(),
            "-std=c11".to_owned(),
        ];
        let flags_b = vec![
            "-std=c11".to_owned(),
            "-ffile-prefix-map=/tmp/b=/prpl".to_owned(),
            "-O3".to_owned(),
        ];
        let k1 = object_key(
            "int f(void){return 1;}",
            &hdr_sha,
            &flags_a,
            "x86_64-linux-musl",
            &cc,
        )?;
        let k2 = object_key(
            "int f(void){return 1;}",
            &hdr_sha,
            &flags_b,
            "x86_64-linux-musl",
            &cc,
        )?;
        assert_eq!(
            k1, k2,
            "sorted cflags and normalized prefix maps must match"
        );
        let k_target = object_key(
            "int f(void){return 1;}",
            &hdr_sha,
            &flags_a,
            "aarch64-linux-musl",
            &cc,
        )?;
        assert_ne!(k1, k_target);
        fs::write(&hdr, b"#define X 2\n")?;
        let hdr_sha2 = hash_header_deps(&[hdr.as_path()])?;
        let k_hdr = object_key(
            "int f(void){return 1;}",
            &hdr_sha2,
            &flags_a,
            "x86_64-linux-musl",
            &cc,
        )?;
        assert_ne!(k1, k_hdr);
        Ok(())
    }
}

#[cfg(test)]
#[path = "object_tests.rs"]
mod extra_tests;
