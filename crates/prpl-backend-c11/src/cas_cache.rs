//! Unison-style content-addressed compilation cache (`$XDG_CACHE_HOME/prpl/cas/`).
//!
//! Computes a deterministic SHA-256 digest over `(PRPL_VERSION, host_arch, compiler,
//! target, opt_level, sanitize, tsan, emitted C11 source)`. Identical semantic programs
//! hit the cache in ~1–2 ms without invoking `zig cc`.
//! Set `PRPL_NO_CACHE=1` to bypass for cold-compile measurements.

use crate::cross::BuildOptions;
use sha2::{Digest, Sha256};

use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
mod identity;
pub mod object;

pub(super) fn compiler_digest() -> &'static str {
    #[cfg(target_os = "linux")]
    return identity::digest();
    #[cfg(not(target_os = "linux"))]
    prpl_query::current_exe_sha256()
}

/// Bind an emitted LLVM source and its flags to both the PRPL and Zig compilers.
pub fn llvm_key(source: &str, flags: &[String], compiler: &Path) -> Option<String> {
    cache_dir().and_then(|_| llvm_output_key(source, flags, compiler, compiler_digest()))
}

fn llvm_output_key(
    source: &str,
    flags: &[String],
    compiler: &Path,
    digest: &str,
) -> Option<String> {
    let mut hash = Sha256::new();
    hash.update(b"prpl-llvm-cas-v2");
    hash.update(digest);
    for flag in flags {
        hash.update(flag.as_bytes());
        hash.update([0]);
    }
    hash.update([0]);
    hash.update(source.as_bytes());
    tool_key(&format!("{:x}", hash.finalize()), compiler).ok()
}

fn detect_mem_engine(c_source: &str) -> &'static str {
    if c_source.contains("#define PRPL_MEM_ENGINE_SLAB") {
        "slab"
    } else if c_source.contains("#define PRPL_MEM_ENGINE_HEAP") {
        "heap"
    } else if c_source.contains("#define PRPL_FIXED_SLAB") {
        "fixed_slab"
    } else {
        "tree"
    }
}

/// Compute the deterministic content-addressed SHA-256 cache key.
pub fn content_hash(c_source: &str, opts: &BuildOptions) -> String {
    let cc = std::env::var(prpl_constants::env::CC).unwrap_or_default();
    let matrix = prpl_query::pipeline::CacheMatrixKey {
        target_triple: format!(
            "{}-{}:{cc}:{}:{}:{}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            opts.target.zig_triple(),
            opts.tls_provider.as_str(),
            u8::from(opts.requires_tls),
        ),
        opt_level: opts.opt_level,
        mem_engine: detect_mem_engine(c_source).to_owned(),
        backend: "c11".to_owned(),
        sanitize: opts.sanitize,
        tsan: opts.tsan,
        small: opts.small,
        deterministic: opts.deterministic,
        compiler_sha: compiler_digest().to_owned(),
    };
    matrix.digest(c_source)
}

pub(crate) fn cache_dir() -> Option<PathBuf> {
    if std::env::var(prpl_constants::env::NO_CACHE).ok().as_deref() == Some("1") {
        return None;
    }
    if let Ok(custom) = std::env::var(prpl_constants::CACHE_DIR_ENV)
        && !custom.is_empty()
    {
        return Some(PathBuf::from(custom).join("cas"));
    }
    if let Ok(xdg) = std::env::var(prpl_constants::env::XDG_CACHE_HOME)
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("prpl").join("cas"));
    }
    if let Ok(home) = std::env::var(prpl_constants::env::HOME)
        && !home.is_empty()
    {
        return Some(PathBuf::from(home).join(".cache").join("prpl").join("cas"));
    }
    None
}

pub(super) fn ensure_private_dir(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).is_err() {
            return false;
        }
    }
    true
}

/// Qualify the semantic key with the exact compiler selected by the host tool resolver.
pub(crate) fn tool_key(source_key: &str, compiler: &Path) -> io::Result<String> {
    let path = compiler.canonicalize()?;
    let metadata = path.metadata()?;
    let mut hash = Sha256::new();
    // Debug flags and staging paths changed. Invalidate compiled artifacts while
    // keeping the source identity stable for tools that compare semantic keys.
    hash.update(b"prpl-compiler-output-v3:");
    hash.update(source_key);
    hash.update(path.as_os_str().as_encoded_bytes());
    hash.update(metadata.len().to_le_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        for value in [metadata.dev(), metadata.ino()] {
            hash.update(value.to_le_bytes());
        }
        hash.update(metadata.ctime().to_le_bytes());
        hash.update(metadata.ctime_nsec().to_le_bytes());
    }
    #[cfg(not(unix))]
    {
        let mut file = fs::File::open(path)?;
        io::copy(&mut file, &mut hash)?;
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn cache_entry(hash: &str, extension: &str) -> Option<(PathBuf, PathBuf)> {
    if hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let dir = cache_dir()?;
    Some((
        dir.join(format!("{hash}.{extension}")),
        dir.join(format!("{hash}.{extension}.sha256")),
    ))
}

fn validate_to(entry: &Path, checksum: &Path, mut output: impl Write) -> io::Result<()> {
    for file in [entry, checksum] {
        let meta = fs::symlink_metadata(file)?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    let mut expected = String::new();
    fs::File::open(checksum)?
        .take(65)
        .read_to_string(&mut expected)?;
    if expected.len() != 64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut input = fs::File::open(entry)?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
        output.write_all(&buffer[..count])?;
    }
    if expected != format!("{:x}", digest.finalize()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

/// Keep staged objects on the destination filesystem for atomic publication.
pub fn output_directory(output: &Path) -> &Path {
    output
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

pub(super) fn checked_copy(
    entry: &Path,
    checksum: &Path,
    output: &Path,
    executable: bool,
) -> io::Result<()> {
    let parent = output_directory(output);
    let mut copy = tempfile::NamedTempFile::new_in(parent)?;
    validate_to(entry, checksum, &mut copy)?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        copy.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    copy.persist(output)?;
    Ok(())
}

pub(crate) fn restore(hash: &str, extension: &str, output: &Path, executable: bool) -> bool {
    let Some((entry, checksum)) = cache_entry(hash, extension) else {
        return false;
    };
    checked_copy(&entry, &checksum, output, executable).is_ok()
}

pub(crate) fn store(hash: &str, extension: &str, built: &Path) -> io::Result<()> {
    let Some((entry, checksum)) = cache_entry(hash, extension) else {
        return Ok(());
    };
    let Some(dir) = entry.parent().filter(|dir| ensure_private_dir(dir)) else {
        return Ok(());
    };
    let mut source = fs::File::open(built)?;
    let mut copy = tempfile::NamedTempFile::new_in(dir)?;
    io::copy(&mut source, &mut copy)?;
    copy.rewind()?;
    let mut digest = Sha256::new();
    io::copy(&mut copy, &mut digest)?;
    let mut receipt = tempfile::NamedTempFile::new_in(dir)?;
    write!(receipt, "{:x}", digest.finalize())?;
    // Readers validate the exact opened bytes even when another build replaces either file.
    copy.persist(&entry)?;
    receipt.persist(checksum)?;
    Ok(())
}

/// Materialize a previously compiled binary only after checking its digest.
pub fn try_restore_cached_binary(hash: &str, out_bin: &Path) -> bool {
    restore(hash, "bin", out_bin, true)
}

/// Keep an intact cache entry, or atomically replace a damaged entry.
pub fn store_cached_binary(hash: &str, built_bin: &Path) {
    if let Some((entry, checksum)) = cache_entry(hash, "bin")
        && validate_to(&entry, &checksum, io::sink()).is_ok()
    {
        return;
    }
    let _ = store(hash, "bin", built_bin);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_next_to_the_binary_even_for_relative_output() {
        assert_eq!(output_directory(Path::new("program")), Path::new("."));
        assert_eq!(
            output_directory(Path::new("build/bin/program")),
            Path::new("build/bin")
        );
        let target = std::env::temp_dir();
        assert_eq!(output_directory(&target.join("program")), target);
    }

    #[test]
    fn llvm_keys_include_exact_flag_boundaries_source_and_both_compilers() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let compiler = temp.path().join("zig");
        let flags = ["-O3".to_owned(), "-s".to_owned()];
        let key = |source, args: &[String], cli| llvm_output_key(source, args, &compiler, cli);
        assert!(key("body", &flags, "abc").is_none());
        fs::write(&compiler, b"compiler")?;
        let expected = Sha256::digest(b"prpl-llvm-cas-v2abc-O3\0-s\0\0body");
        let first = key("body", &flags, "abc");
        assert_eq!(first, Some(tool_key(&format!("{expected:x}"), &compiler)?));
        assert_ne!(first, key("body", &flags, "def"));
        assert_ne!(first, key("body", &["-O3-s".to_owned()], "abc"));
        assert_ne!(first, key("edited", &flags, "abc"));
        fs::write(&compiler, b"replacement compiler")?;
        assert_ne!(first, key("body", &flags, "abc"));
        Ok(())
    }

    #[test]
    fn native_cache_identity_tracks_source_and_compiler_replacement() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let compiler = temp.path().join("compiler");
        let replacement = temp.path().join("replacement");
        assert_eq!(
            tool_key("source", &compiler).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        fs::write(&compiler, b"version1")?;
        let key = tool_key("source", &compiler)?;
        assert_eq!(key, tool_key("source", &compiler)?);
        assert_ne!(key, tool_key("edited", &compiler)?);
        fs::write(&replacement, b"version2")?;
        fs::rename(&replacement, &compiler)?;
        assert_ne!(key, tool_key("source", &compiler)?);
        Ok(())
    }

    #[test]
    fn matching_digest_does_not_authorize_an_empty_binary() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let entry = temp.path().join("entry");
        let receipt = temp.path().join("receipt");
        let output = temp.path().join("previous");
        fs::write(&output, b"previous")?;
        fs::write(&entry, b"")?;
        fs::write(&receipt, format!("{:x}", Sha256::digest(b"")))?;
        assert!(checked_copy(&entry, &receipt, &output, false).is_err());
        assert_eq!(fs::read(&output)?, b"previous");
        Ok(())
    }

    #[test]
    fn corrupted_and_linked_cache_entries_preserve_the_output() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let entry = temp.path().join("entry");
        let receipt = temp.path().join("receipt");
        let output = temp.path().join("previous");
        let content = vec![42; 8193];
        let digest = format!("{:x}", Sha256::digest(&content));
        fs::write(&output, b"previous")?;
        fs::write(&entry, &content)?;
        for invalid in [String::new(), "0".repeat(64), format!("{digest}0")] {
            fs::write(&receipt, invalid)?;
            assert!(checked_copy(&entry, &receipt, &output, false).is_err());
            assert_eq!(fs::read(&output)?, b"previous");
        }
        fs::write(&receipt, digest)?;
        #[cfg(unix)]
        {
            let alias = temp.path().join("alias");
            std::os::unix::fs::symlink(&entry, &alias)?;
            assert!(checked_copy(&alias, &receipt, &output, false).is_err());
            fs::remove_file(&alias)?;
            std::os::unix::fs::symlink(&receipt, &alias)?;
            assert!(checked_copy(&entry, &alias, &output, false).is_err());
            assert_eq!(fs::read(&output)?, b"previous");
        }
        checked_copy(&entry, &receipt, &output, false)?;
        assert_eq!(fs::read(output)?, content);
        Ok(())
    }
}

#[cfg(test)]
#[path = "cas_cache/extra_tests.rs"]
mod extra_tests;
