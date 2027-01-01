//! Exercise tool discovery in a child process without changing the test runner's environment.
#![cfg(unix)]

use prpl_backend::toolchain;
use prpl_test_support::{TempWorkspace, minimal_manifest};
use std::env;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

fn check_selection(root: &Path) {
    let compiler = toolchain::command("compiler").unwrap();
    assert_eq!(compiler.get_program(), root.join("host/compiler"));
    let (_, search) = compiler.get_envs().find(|(key, _)| *key == "PATH").unwrap();
    let expected = ["plain", "directory", "redirect", "host"].map(|name| root.join(name));
    assert_eq!(
        env::split_paths(search.unwrap()).collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        toolchain::command("local-only").unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
}

fn executable(work: &TempWorkspace, name: &str) {
    let path = work.write_file(name, "");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn compiler_and_subcommands_exclude_package_paths() {
    if let Some(root) = env::var_os(prpl_constants::env::TEST_TOOL_ROOT) {
        check_selection(Path::new(&root));
        return;
    }
    let work = TempWorkspace::new("toolchain");
    let root = work.path().canonicalize().unwrap();
    work.write_file("package/pkg.toml", &minimal_manifest("local", "1.0.0"));
    work.write_file("plain/compiler", "");
    fs::create_dir_all(root.join("package/src")).unwrap();
    fs::create_dir_all(root.join("directory/compiler")).unwrap();
    fs::create_dir(root.join("redirect")).unwrap();
    for file in [
        "package/bin/compiler",
        "package/bin/local-only",
        "host/compiler",
        "relative/compiler",
    ] {
        executable(&work, file);
    }
    symlink(root.join("package/bin"), root.join("alias")).unwrap();
    symlink(root.join("host"), root.join("package/escape")).unwrap();
    symlink(
        root.join("package/bin/compiler"),
        root.join("redirect/compiler"),
    )
    .unwrap();
    let mut paths = vec!["../../relative".into()];
    paths.extend(
        [
            "package/escape",
            "package/bin",
            "alias",
            "plain/compiler",
            "plain",
            "directory",
            "redirect",
            "host",
        ]
        .map(|dir| root.join(dir)),
    );
    let child = Command::new(env::current_exe().unwrap())
        .current_dir(root.join("package/src"))
        .env(prpl_constants::env::TEST_TOOL_ROOT, &root)
        .env("PATH", env::join_paths(paths).unwrap())
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stdout)
    );
}
