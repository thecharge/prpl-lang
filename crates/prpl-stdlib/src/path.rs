//! Pure cross-platform `std/path` module (`TargetSupport::ALL`: VM, C11, LLVM, WASM, `no_std`).
//!
//! Uses POSIX `/` semantics everywhere so behavior is 100% deterministic across all 7 backends.

use crate::catalog::{StdMemberSpec, std_m};

/// Canonical method names for `std/path`.
pub const NAMES: &[&str] = &[
    "join",
    "dirname",
    "basename",
    "ext",
    "stem",
    "normalize",
    "is_abs",
    "relative",
    "split",
    "with_ext",
    "sep",
];

/// Canonical catalog entries for `std/path`.
pub const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "join",
        "path.join(a: text, b: text): text",
        "Join two path segments; returns b if b is absolute.",
    ),
    std_m(
        "dirname",
        "path.dirname(p: text): text",
        "Return the parent directory of path p.",
    ),
    std_m(
        "basename",
        "path.basename(p: text): text",
        "Return the final path component of p.",
    ),
    std_m(
        "ext",
        "path.ext(p: text): text",
        "Return the file extension without leading dot, or empty text.",
    ),
    std_m(
        "stem",
        "path.stem(p: text): text",
        "Return the filename without its final extension.",
    ),
    std_m(
        "normalize",
        "path.normalize(p: text): text",
        "Lexically normalize slashes, '.' and '..' components.",
    ),
    std_m(
        "is_abs",
        "path.is_abs(p: text): bool",
        "Return true when p starts with '/'.",
    ),
    std_m(
        "relative",
        "path.relative(base: text, target: text): text",
        "Compute the relative path from base to target.",
    ),
    std_m(
        "split",
        "path.split(p: text): text[]",
        "Split a path into its non-empty components.",
    ),
    std_m(
        "with_ext",
        "path.with_ext(p: text, ext: text): text",
        "Return p with its file extension replaced (or removed if ext is empty).",
    ),
    std_m(
        "sep",
        "path.sep(): text",
        "Return the canonical path separator ('/').",
    ),
];

/// Canonical separator.
#[must_use]
pub const fn sep() -> &'static str {
    "/"
}

/// True when `p` starts with `/`.
#[must_use]
pub fn is_abs(p: &str) -> bool {
    p.starts_with('/')
}

/// Join two paths. If `b` is absolute, returns `b`.
#[must_use]
pub fn join(a: &str, b: &str) -> String {
    if b.is_empty() {
        return a.to_owned();
    }
    if a.is_empty() || b.starts_with('/') {
        return b.to_owned();
    }
    if a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

fn trim_trailing_slashes(p: &str) -> &str {
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() && p.starts_with('/') {
        "/"
    } else {
        trimmed
    }
}

/// Return the parent directory of `p`.
#[must_use]
pub fn dirname(p: &str) -> String {
    if p.is_empty() {
        return ".".to_owned();
    }
    let clean = trim_trailing_slashes(p);
    if clean == "/" {
        return "/".to_owned();
    }
    match clean.rfind('/') {
        None => ".".to_owned(),
        Some(0) => "/".to_owned(),
        Some(idx) => {
            let head = clean[..idx].trim_end_matches('/');
            if head.is_empty() {
                "/".to_owned()
            } else {
                head.to_owned()
            }
        }
    }
}

/// Return the final component of `p`.
#[must_use]
pub fn basename(p: &str) -> String {
    if p.is_empty() {
        return String::new();
    }
    let clean = trim_trailing_slashes(p);
    if clean == "/" {
        return "/".to_owned();
    }
    match clean.rfind('/') {
        None => clean.to_owned(),
        Some(idx) => clean[idx + 1..].to_owned(),
    }
}

/// Return the extension without leading `.`, or `""`.
#[must_use]
pub fn ext(p: &str) -> String {
    let base = basename(p);
    if base.is_empty() || base == "/" || base == "." || base == ".." {
        return String::new();
    }
    match base.rfind('.') {
        Some(0) | None => String::new(),
        Some(idx) => base[idx + 1..].to_owned(),
    }
}

/// Return the filename without its final extension.
#[must_use]
pub fn stem(p: &str) -> String {
    let base = basename(p);
    if base.is_empty() || base == "/" || base == "." || base == ".." {
        return base;
    }
    match base.rfind('.') {
        Some(0) | None => base,
        Some(idx) => base[..idx].to_owned(),
    }
}

/// Lexically normalize slashes, `.`, and `..` components.
#[must_use]
pub fn normalize(p: &str) -> String {
    if p.is_empty() {
        return ".".to_owned();
    }
    let abs = p.starts_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if let Some(&last) = stack.last()
                && last != ".."
            {
                stack.pop();
            } else if !abs {
                stack.push("..");
            }
        } else {
            stack.push(seg);
        }
    }
    if stack.is_empty() {
        return if abs { "/".to_owned() } else { ".".to_owned() };
    }
    let joined = stack.join("/");
    if abs { format!("/{joined}") } else { joined }
}

/// Compute a relative path from `base` to `target`.
#[must_use]
pub fn relative(base: &str, target: &str) -> String {
    let b_norm = normalize(base);
    let t_norm = normalize(target);
    let b_parts: Vec<&str> = b_norm
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let t_parts: Vec<&str> = t_norm
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let mut common = 0usize;
    while common < b_parts.len() && common < t_parts.len() && b_parts[common] == t_parts[common] {
        common += 1;
    }
    let mut out: Vec<&str> = Vec::new();
    out.resize(b_parts.len() - common, "..");
    for part in &t_parts[common..] {
        out.push(part);
    }
    if out.is_empty() {
        ".".to_owned()
    } else {
        out.join("/")
    }
}

/// Split `p` into non-empty path components (leading `/` is included as `"/"` for absolute paths).
#[must_use]
pub fn split(p: &str) -> Vec<String> {
    let mut out = Vec::new();
    if p.starts_with('/') {
        out.push("/".to_owned());
    }
    for seg in p.split('/') {
        if !seg.is_empty() {
            out.push(seg.to_owned());
        }
    }
    out
}

/// Replace (or remove if `new_ext` is empty) the extension of `p`.
#[must_use]
pub fn with_ext(p: &str, new_ext: &str) -> String {
    let clean_ext = new_ext.strip_prefix('.').unwrap_or(new_ext);
    let dir = dirname(p);
    let st = stem(p);
    let filename = if clean_ext.is_empty() {
        st
    } else {
        format!("{st}.{clean_ext}")
    };
    if p.contains('/') {
        join(&dir, &filename)
    } else {
        filename
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_basics() {
        assert_eq!(sep(), "/");
        assert!(is_abs("/a/b"));
        assert!(!is_abs("a/b"));
        assert_eq!(join("a", "b"), "a/b");
        assert_eq!(join("a/", "b"), "a/b");
        assert_eq!(join("a", "/b"), "/b");
        assert_eq!(dirname("/a/b/c.txt"), "/a/b");
        assert_eq!(dirname("c.txt"), ".");
        assert_eq!(dirname("/"), "/");
        assert_eq!(basename("/a/b/c.txt"), "c.txt");
        assert_eq!(basename("/a/b/"), "b");
    }

    #[test]
    fn path_edge_cases() {
        assert_eq!(ext("archive.tar.gz"), "gz");
        assert_eq!(ext(".gitignore"), "");
        assert_eq!(stem("archive.tar.gz"), "archive.tar");
        assert_eq!(stem(".gitignore"), ".gitignore");
        assert_eq!(normalize("/a/b/../c/./d//"), "/a/c/d");
        assert_eq!(normalize("a/../../b"), "../b");
        assert_eq!(relative("/a/b/c", "/a/d/e"), "../../d/e");
        assert_eq!(relative("/a/b", "/a/b"), ".");
        assert_eq!(split("/a/b/c"), vec!["/", "a", "b", "c"]);
        assert_eq!(with_ext("/a/b.txt", "md"), "/a/b.md");
        assert_eq!(with_ext("/a/b.txt", ""), "/a/b");
    }
}
