//! Unison-style content-addressed compilation cache (`$XDG_CACHE_HOME/prpl/cas/`).
//!
//! Computes a deterministic SHA-256 digest over `(PRPL_VERSION, host_arch, compiler,
//! target, opt_level, sanitize, tsan, emitted C11 source)`. Identical semantic programs
//! hit the cache in ~1–2 ms without invoking `zig cc`.
//! Set `PRPL_NO_CACHE=1` to bypass for cold-compile measurements.

use crate::cross::BuildOptions;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Compute the deterministic content-addressed SHA-256 cache key.
pub fn content_hash(c_source: &str, opts: &BuildOptions) -> String {
    let mut h = Sha256::new();
    h.update(b"prpl-cas-v2:");
    h.update(env!("CARGO_PKG_VERSION").as_bytes());
    h.update(b":");
    h.update(std::env::consts::OS.as_bytes());
    h.update(b"-");
    h.update(std::env::consts::ARCH.as_bytes());
    h.update(b":");
    h.update(std::env::var("CC").unwrap_or_default().as_bytes());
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
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("prpl").join("cas"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return Some(PathBuf::from(home).join(".cache").join("prpl").join("cas"));
    }
    None
}

fn ensure_private_dir(dir: &Path) -> bool {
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

/// Store a freshly compiled binary atomically into the user-private content-addressed cache.
pub fn store_cached_binary(hash: &str, built_bin: &Path) {
    let Some(dir) = cache_dir() else {
        return;
    };
    if !ensure_private_dir(&dir) {
        return;
    }
    let final_path = dir.join(format!("{hash}.bin"));
    if final_path.is_file() {
        return;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = dir.join(format!("{hash}.{}.{seq}.tmp", std::process::id()));
    if fs::copy(built_bin, &tmp_path).is_ok() {
        let _ = fs::rename(&tmp_path, &final_path);
    } else {
        let _ = fs::remove_file(&tmp_path);
    }
}
