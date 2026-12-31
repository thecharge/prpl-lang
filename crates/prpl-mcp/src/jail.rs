//! Canonicalized workspace root jail preventing path traversal and symlink escapes.

use crate::protocol::{ERR_INVALID_PARAMS, RpcError};
use std::io;
use std::path::{Component, Path, PathBuf};

/// Canonicalize the workspace root directory and confirm it is an existing directory.
pub fn canonicalize_root(root: &Path) -> io::Result<PathBuf> {
    let canonical = root.canonicalize()?;
    if !canonical.is_dir() {
        return Err(io::Error::from(io::ErrorKind::NotADirectory));
    }
    Ok(canonical)
}

/// Resolve a user-supplied path strictly within `canonical_root`.
///
/// Rejects `..` parent traversal, out-of-root absolute paths, and symlinks whose
/// canonical target escapes `canonical_root` with JSON-RPC `-32602` (`ERR_INVALID_PARAMS`).
pub fn resolve_jailed_path(canonical_root: &Path, requested: &str) -> Result<PathBuf, RpcError> {
    if requested.is_empty() || requested.contains('\0') {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "path must be a non-empty UTF-8 path without NUL bytes",
        ));
    }
    let req_path = Path::new(requested);
    for comp in req_path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(RpcError::new(
                ERR_INVALID_PARAMS,
                format!("path traversal outside root is forbidden: {requested}"),
            ));
        }
    }
    let candidate = if req_path.is_absolute() {
        req_path.to_path_buf()
    } else {
        canonical_root.join(req_path)
    };
    let resolved = candidate.canonicalize().map_err(|err| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("cannot resolve path `{requested}` under root: {err}"),
        )
    })?;
    if !resolved.starts_with(canonical_root) {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            format!("path escapes workspace root jail (symlink or absolute escape): {requested}"),
        ));
    }
    Ok(resolved)
}
