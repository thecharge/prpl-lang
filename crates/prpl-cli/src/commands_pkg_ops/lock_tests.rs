use super::{load_manifest, resolve_local_lockfile};
use prpl_test_support::{TempWorkspace, minimal_manifest};

fn workspace() -> TempWorkspace {
    let dir = TempWorkspace::new("workspace-lock");
    dir.write_file(
        "pkg.toml",
        include_str!("../../../../examples/21_payments_workspace/pkg.toml"),
    );
    for member in ["money", "ledger", "risk", "app"] {
        dir.write_file(
            &format!("{member}/pkg.toml"),
            &minimal_manifest(member, "1.0.0"),
        );
    }
    dir
}

#[test]
fn offline_lock_binds_all_member_sources() {
    let dir = workspace();
    let manifest = load_manifest(dir.path()).unwrap();
    let roots = || {
        resolve_local_lockfile(dir.path(), &manifest, true)
            .unwrap()
            .0
            .root
    };
    let before = roots();
    let names: Vec<_> = before.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["app", "ledger", "money", "risk"]);
    assert!(before.iter().all(|r| r.source_sha256.is_some()));
    dir.write_prpl("money/lib.prpl", "fn value(): int { return 7 }\n");
    let after = roots();
    assert_ne!(before[2].source_sha256, after[2].source_sha256);
    assert_eq!(before[0], after[0]);
    let dir_arg = dir.path().to_str().unwrap().to_owned();
    let write = ["--offline".to_owned(), dir_arg.clone()];
    let frozen = ["--offline".to_owned(), "--frozen".to_owned(), dir_arg];
    assert_eq!(super::cmd_lock(&write), 0);
    let path = dir.path().join("prpl.lock");
    let bytes = std::fs::read_to_string(&path).unwrap();
    let recorded = prpl_pkg::Lockfile::from_toml(&bytes, "prpl.lock").unwrap();
    assert_eq!(recorded.root, after);
    dir.write_prpl("money/lib.prpl", "fn value(): int { return 8 }\n");
    assert_eq!(super::cmd_lock(&frozen), 3);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), bytes);
    dir.write_prpl("money/lib.prpl", "fn value(): int { return 7 }\n");
    assert_eq!(super::cmd_lock(&frozen), 0);
}

#[cfg(unix)]
#[test]
fn unreadable_member_is_a_lock_diagnostic() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = workspace();
    let manifest = load_manifest(dir.path()).unwrap();
    let source = dir.write_prpl("money/lib.prpl", "fn value(): int { return 7 }\n");
    let resolve = || resolve_local_lockfile(dir.path(), &manifest, true);
    let original = resolve().unwrap().0;
    let args = [
        "--offline".to_owned(),
        dir.path().to_str().unwrap().to_owned(),
    ];
    assert_eq!(super::cmd_lock(&args), 0);
    let path = dir.path().join("prpl.lock");
    let before = fs::read(&path).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o000)).unwrap();
    let result = resolve();
    let status = super::cmd_lock(&args);
    fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(result.unwrap_err().code, "E033");
    assert_eq!(status, 3);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(super::cmd_lock(&args), 0);
    assert_eq!(resolve().unwrap().0, original);
}
