//! Unit tests for `path.rs` boundary conditions.

use crate::path::{basename, dirname, ext, join, normalize, split, stem, with_ext};

#[test]
fn path_join_dirname_basename_boundaries() {
    for (a, b, want) in [("a", "", "a"), ("", "b", "b")] {
        assert_eq!(join(a, b), want);
    }
    for (p, want) in [("", "."), ("///", "/"), ("/foo", "/"), ("///foo", "/")] {
        assert_eq!(dirname(p), want);
    }
    for (p, want) in [("", ""), ("/", "/"), ("plain", "plain")] {
        assert_eq!(basename(p), want);
    }
}

#[test]
fn path_ext_stem_normalize_split_boundaries() {
    for p in ["", "/", ".", "..", "noext"] {
        assert_eq!(ext(p), "");
        assert_eq!(stem(p), p);
    }
    for (p, want) in [("", "."), ("/..", "/"), (".", "."), ("../a", "../a")] {
        assert_eq!(normalize(p), want);
    }
    assert_eq!(split("a/b"), vec!["a", "b"]);
    assert_eq!(with_ext("file.txt", ".rs"), "file.rs");
    assert_eq!(with_ext("file.txt", ""), "file");
}
