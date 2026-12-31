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
    check_locked_package(root.path(), "pkg.lock", &entry.into(), None, &mut errors);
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
    check_locked_package(root.path(), "pkg.lock", &entry.into(), None, &mut errors);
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

// Pre-tree locks hash sorted top-level names and raw bytes without separators.
// Independently generated with printf 'a.prplalphaz.prplomega' | sha256sum.
const LEGACY_SHA: &str = "a5f3a13df03b4bf284c4827a51f9cf708b712739a040437bcb467148e2aa53d8";

fn lock_errors(dir: &Path) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    check_lockfile(dir, "main.prpl", &mut errors);
    errors
}

#[test]
fn absent_lock_and_unreadable_lock_have_different_outcomes() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let lock = dir.join("prpl.lock");
    assert!(lock_errors(dir).is_empty());
    fs::write(&lock, [0xff, 0xfe]).unwrap();
    let errors = lock_errors(dir);
    assert_eq!(
        errors,
        [prpl_diag::dependencies::unreadable_hash_file(
            lock.display().to_string(),
            1
        )]
    );
    fs::write(&lock, "package = []\n").unwrap();
    assert!(lock_errors(dir).is_empty());
}

fn legacy_library(dir: &Path) -> PathBuf {
    let dep = dir.join("lib");
    let lock =
        format!("[[package]]\nidentity = 'library'\nsource = 'lib'\nsha256 = '{LEGACY_SHA}'\n");
    fs::write(dir.join("prpl.lock"), lock).unwrap();
    assert_eq!(
        lock_errors(dir),
        [prpl_diag::dependencies::missing_hash_directory(
            dep.display().to_string(),
            1
        )]
    );
    fs::create_dir_all(dep.join("nested")).unwrap();
    fs::write(dep.join("nested/other.prpl"), "outside legacy coverage").unwrap();
    fs::write(dep.join("z.prpl"), "omega").unwrap();
    fs::write(dep.join("a.prpl"), "alpha").unwrap();
    dep
}

#[test]
fn legacy_lock_requires_the_directory_and_exact_sorted_top_level_contents() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let dep = legacy_library(dir);
    let file = dep.join("z.prpl");
    // Make the enumeration order independent of the host filesystem.
    let mut reversed = fs::read_dir(&dep)
        .unwrap()
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap();
    reversed.sort_by_key(|entry| std::cmp::Reverse(entry.file_name()));
    assert_eq!(
        hash_package_entries(reversed.into_iter().map(Ok)).unwrap(),
        LEGACY_SHA
    );
    assert_eq!(hash_package_dir(&dep).unwrap(), LEGACY_SHA);
    assert!(lock_errors(dir).is_empty());
    fs::write(&file, "changed").unwrap();
    let changed = "dcb6a2e5f0fba7e8da2683031ed31dc1d6bee179f3f6985f826dcaddd953744b";
    assert_eq!(
        lock_errors(dir),
        [prpl_diag::imports::checksum(
            "main.prpl",
            1,
            "library",
            LEGACY_SHA,
            changed
        )]
    );
    fs::write(&file, "omega").unwrap();
    assert!(lock_errors(dir).is_empty());
}

#[test]
fn failed_open_and_incomplete_enumeration_cannot_return_a_digest() {
    use std::io::{Error, ErrorKind};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    assert_eq!(
        hash_package_dir(&dir.join("missing")).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    fs::write(dir.join("seen.prpl"), "data").unwrap();
    let entries = fs::read_dir(dir)
        .unwrap()
        .chain([Err(Error::from(ErrorKind::PermissionDenied))]);
    assert_eq!(
        hash_package_entries(entries).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    assert!(hash_package_dir(dir).is_ok());
}

#[test]
fn file_removed_after_enumeration_cannot_yield_a_partial_hash() {
    use std::io::ErrorKind;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let path = dir.join("disappears.prpl");
    fs::write(&path, "content").unwrap();
    let baseline = hash_package_dir(dir).unwrap();
    let mut entries = fs::read_dir(dir).unwrap();
    // Complete metadata collection, then produce end-of-directory after unlinking.
    let scan = std::iter::from_fn(|| {
        let next = entries.next();
        if next.is_none() {
            fs::remove_file(&path).unwrap();
        }
        next
    });
    assert_eq!(
        hash_package_entries(scan).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    fs::write(path, "content").unwrap();
    assert_eq!(hash_package_dir(dir).unwrap(), baseline);
}

#[cfg(unix)]
#[test]
fn vanished_metadata_is_reported_instead_of_skipping_a_file() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("gone.prpl");
    fs::write(&path, "content").unwrap();
    let entry = fs::read_dir(root.path()).unwrap().next().unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(
        hash_package_entries([entry]).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
}

#[cfg(unix)]
#[test]
fn unreadable_legacy_source_reports_the_package_path_and_recovers() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let dep = legacy_library(dir);
    let path = dep.join("z.prpl");
    let original = fs::metadata(&path).unwrap().permissions();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    // Privileged builds can still read mode-zero files.
    let readable = fs::read(&path).is_ok();
    let errors = lock_errors(dir);
    fs::set_permissions(&path, original).unwrap();
    if readable {
        assert!(errors.is_empty());
    } else {
        assert_eq!(
            errors,
            [prpl_diag::dependencies::unreadable_hash_file(
                dep.display().to_string(),
                1
            )]
        );
    }
    assert!(lock_errors(dir).is_empty());
}
