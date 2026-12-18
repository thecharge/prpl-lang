//! Package validation must preserve export visibility and lock integrity.
use super::*;

#[test]
fn module_revisits_collect_exports_without_repeating_statement_errors() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("lib.prpl");
    fs::write(
        &file,
        "export fn public_value(): int { return 1 }\nprint(1)\n",
    )
    .unwrap();
    for visited in [false, true] {
        let mut exports = ImportedExports::default();
        let mut errors = Vec::new();
        collect_module_file_symbols(&file, visited, &mut exports, &mut Vec::new(), &mut errors);
        assert!(exports.exported_values.contains("public_value"));
        assert_eq!(errors.len(), usize::from(!visited));
    }
}

#[test]
fn legacy_lock_detects_a_changed_dependency() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("lib.prpl");
    fs::write(&file, "print(1)").unwrap();
    let entry = toml::toml! {
        identity = "library"
        source = "."
        sha256 = "stale"
    };
    let mut errors = Vec::new();
    check_locked_package(root.path(), "pkg.lock", &entry.into(), &mut errors);
    assert_eq!(errors.len(), 1);
}

#[cfg(unix)]
#[test]
fn unavailable_tree_input_cannot_silently_pass_lock_validation() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("lib.prpl");
    fs::write(&file, "print(1)").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    let entry = toml::toml! {
        identity = "library"
        source = "."
        tree_sha256 = "stale"
    };
    let mut errors = Vec::new();
    check_locked_package(root.path(), "pkg.lock", &entry.into(), &mut errors);
    // Privileged builds can still read mode-zero files and must reject the stale hash.
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, prpl_diag::code::E033);
}
