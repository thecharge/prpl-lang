//! Shared local documentation checks.
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

pub(super) fn write_or_verify_doc(rel_path: &str, generated: &str) {
    let full = repo_root().join(rel_path);
    if std::env::var_os(prpl_constants::env::WRITE_DOCS).is_some() {
        if let Some(p) = full.parent() {
            fs::create_dir_all(p).expect("create docs parent");
        }
        fs::write(&full, generated).expect("write generated doc");
        return;
    }
    let existing = fs::read_to_string(&full)
        .unwrap_or_else(|_| panic!("missing generated doc {rel_path}; run with PRPL_WRITE_DOCS=1"));
    assert_eq!(
        existing, generated,
        "generated doc drift in {rel_path}; rerun with PRPL_WRITE_DOCS=1"
    );
}
