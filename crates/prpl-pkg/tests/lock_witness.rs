//! Verify frozen workspace digests, member failures and diagnostics.
use prpl_config::manifest::{Manifest, WorkspaceConfig};
use prpl_pkg::{
    Lockfile, check_package_graph, load_workspace, lockfile::workspace_roots,
    verify_frozen_lockfile,
};
use prpl_test_support::minimal_manifest;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;

fn workspace(name: &str) -> String {
    toml::to_string(&Manifest {
        workspace: Some(WorkspaceConfig {
            members: vec![name.to_owned()],
            ..Default::default()
        }),
        ..Default::default()
    })
    .unwrap()
}

#[test]
fn member_order_missing_files_and_stale_root() {
    let dir = tempfile::tempdir().unwrap();
    let m = dir.path().join("member");
    fs::create_dir(&m).unwrap();
    fs::write(dir.path().join("pkg.toml"), workspace("member")).unwrap();
    let member = minimal_manifest("member", "1.0.0");
    let mut digest = Sha256::new();
    for (name, data) in [
        ("a.prpl", "fn first(): int { return 1 }\n"),
        ("pkg.toml", member.as_str()),
        ("z.prpl", "fn last(): int { return 2 }\n"),
    ] {
        fs::write(m.join(name), data).unwrap();
        digest.update(name.as_bytes());
        digest.update([0]);
        digest.update((data.len() as u64).to_le_bytes());
        digest.update(data.as_bytes());
    }
    let ws = load_workspace(dir.path()).unwrap();
    let roots = workspace_roots(&ws).unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(
        roots[0].source_sha256,
        Some(format!("{:x}", digest.finalize()))
    );
    let expected = Lockfile {
        lockfile_version: 1,
        prpl_toolchain: "1".to_string(),
        root: roots,
        package: vec![],
    };
    let mut old = expected.clone();
    old.root[0].source_sha256 = None;
    let check =
        |l| verify_frozen_lockfile(l, &expected, &BTreeMap::new(), prpl_constants::LOCK_FILE);
    assert!(check(&expected).is_empty());
    let errors = check(&old);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "E033");
    fs::remove_file(m.join("pkg.toml")).unwrap();
    assert!(workspace_roots(&ws).is_err());
    fs::remove_dir_all(&m).unwrap();
    assert_eq!(workspace_roots(&ws).unwrap_err().code, "E001");
}

#[test]
fn invalid_lock_and_missing_member_are_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("main.prpl");
    let program = prpl_syntax::parse("print(1)", "main.prpl").program;
    fs::write(&path, "print(1)").unwrap();
    fs::write(root.join("pkg.toml"), workspace("lib")).unwrap();
    fs::write(
        root.join(prpl_constants::LOCK_FILE),
        "lockfile_version = \"invalid\"",
    )
    .unwrap();
    assert!(!check_package_graph(&path, &program).is_empty());
    fs::create_dir(root.join("lib")).unwrap();
    fs::write(
        root.join("lib/pkg.toml"),
        minimal_manifest("library", "1.0.0"),
    )
    .unwrap();
    assert!(load_workspace(root).is_ok());
    assert!(!check_package_graph(&path, &program).is_empty());
}

#[cfg(unix)]
#[test]
fn report_unreadable_member_instead_of_panicking() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("main.prpl");
    let program = prpl_syntax::parse("print(1)", "main.prpl").program;
    fs::write(&path, "print(1)").unwrap();
    fs::write(root.join("pkg.toml"), workspace("lib")).unwrap();
    fs::write(
        root.join(prpl_constants::LOCK_FILE),
        "lockfile_version = 1\nprpl_toolchain = \"1\"\n",
    )
    .unwrap();
    fs::create_dir(root.join("lib")).unwrap();
    fs::write(
        root.join("lib/pkg.toml"),
        minimal_manifest("library", "1.0.0"),
    )
    .unwrap();
    let source = root.join("lib/lib.prpl");
    fs::write(&source, "fn value(): int { return 7 }").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(
        fs::read(&source).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    let diagnostics = check_package_graph(&path, &program);
    fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(
        diagnostics.iter().any(|d| d.code == "E033"),
        "{diagnostics:?}"
    );
}
