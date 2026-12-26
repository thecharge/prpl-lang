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
        assert!(exports.exports_value("public_value"));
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

#[test]
fn lock_checks_a_workspace_member_even_without_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = root.join("app");
    fs::create_dir(&app).unwrap();
    let workspace = toml::toml! { [workspace] members = ["app"] };
    fs::write(root.join("pkg.toml"), toml::to_string(&workspace).unwrap()).unwrap();
    let manifest = prpl_test_support::ManifestBuilder::new("app", "1.0.0")
        .level(2)
        .build_toml();
    fs::write(app.join("pkg.toml"), manifest).unwrap();
    let source = app.join("main.prpl");
    fs::write(&source, "print(1)\n").unwrap();
    let ws = crate::load_workspace(root).unwrap();
    let roots = crate::lockfile::workspace_roots(&ws).unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].name, "app");
    assert_eq!(roots[0].version, "1.0.0");
    assert_eq!(
        roots[0].source_sha256.as_deref(),
        Some(crate::fetch::hash_tree_sha256(&app).unwrap().as_str())
    );
    let lock = crate::Lockfile {
        lockfile_version: crate::LOCKFILE_VERSION,
        prpl_toolchain: ">=1.0".into(),
        root: roots,
        package: vec![],
    };
    fs::write(root.join("prpl.lock"), lock.to_canonical_toml().unwrap()).unwrap();
    let check = || {
        let mut errors = Vec::new();
        check_lockfile(&app, "main.prpl", &mut errors);
        errors.into_iter().map(|d| d.code).collect::<Vec<_>>()
    };
    fs::write(app.join("binary"), "output").unwrap();
    assert!(check().is_empty());
    fs::write(&source, "print(2)\n").unwrap();
    assert_eq!(check(), [prpl_diag::code::E033]);
    fs::write(&source, "print(1)\n").unwrap();
    assert!(check().is_empty());
    fs::write(app.join("main_test.prpl"), "test `ok` { assert(true) }").unwrap();
    assert_eq!(check(), [prpl_diag::code::E033]);
}
