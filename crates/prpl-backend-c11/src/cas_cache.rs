//! Unison-style content-addressed compilation cache (`.prpl-cache/cas/`).
//!
//! Computes a deterministic SHA-256 digest over `(PRPL_VERSION, target, opt_level,
//! sanitize, tsan, emitted C11 source)`. Identical semantic programs hit the cache
//! in ~1–2 ms without invoking `zig cc` (even across comment/format edits or moves).
//! Set `PRPL_NO_CACHE=1` to bypass for cold-compile measurements.

use crate::cross::BuildOptions;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Compute the deterministic content-addressed SHA-256 cache key.
pub fn content_hash(c_source: &str, opts: &BuildOptions) -> String {
    let mut h = Sha256::new();
    h.update(b"prpl-cas-v1:");
    h.update(env!("CARGO_PKG_VERSION").as_bytes());
    h.update(b":");
    h.update(opts.target.zig_triple().as_bytes());
    h.update(b":");
    h.update([
        opts.opt_level,
        u8::from(opts.sanitize),
        u8::from(opts.tsan),
        u8::from(opts.deterministic),
    ]);
    h.update(b":");
    h.update(c_source.as_bytes());
    let digest = h.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn cache_dir() -> Option<PathBuf> {
    if std::env::var("PRPL_NO_CACHE").ok().as_deref() == Some("1") {
        return None;
    }
    if let Ok(custom) = std::env::var("PRPL_CACHE_DIR")
        && !custom.is_empty()
    {
        return Some(PathBuf::from(custom).join("cas"));
    }
    Some(std::env::temp_dir().join("prpl_cas_cache"))
}

/// Attempt to materialize a previously compiled binary from the content-addressed cache.
pub fn try_restore_cached_binary(hash: &str, out_bin: &Path) -> bool {
    let Some(dir) = cache_dir() else {
        return false;
    };
    let entry = dir.join(format!("{hash}.bin"));
    if !entry.is_file() {
        return false;
    }
    if fs::copy(&entry, out_bin).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(out_bin, fs::Permissions::from_mode(0o755));
    }
    true
}

/// Store a freshly compiled binary atomically into the content-addressed cache.
pub fn store_cached_binary(hash: &str, built_bin: &Path) {
    let Some(dir) = cache_dir() else {
        return;
    };
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let final_path = dir.join(format!("{hash}.bin"));
    if final_path.is_file() {
        return;
    }
    let tmp_path = dir.join(format!("{hash}.{}.tmp", std::process::id()));
    if fs::copy(built_bin, &tmp_path).is_ok() {
        let _ = fs::rename(&tmp_path, &final_path);
    }
}
