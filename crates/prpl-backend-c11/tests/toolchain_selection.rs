//! Verify public compiler selection with a private PATH, independently of installed Zig versions.
#![cfg(unix)]

use prpl_backend_c11::{BuildOptions, CrossTarget, build_compiler_args};
use std::path::Path;
use std::process::Command;

const SYSTEM_CC: &str = prpl_constants::env::TEST_SYSTEM_CC;

#[test]
fn missing_zig_allows_native_cc_and_rejects_cross_compilation() {
    if let Some(cc) = std::env::var_os(SYSTEM_CC) {
        let select = |target| {
            build_compiler_args(
                Path::new("main.c"),
                Path::new("main"),
                &BuildOptions {
                    target,
                    ..BuildOptions::default()
                },
            )
        };
        assert_eq!(
            select(CrossTarget::HostNative).unwrap_err(),
            prpl_diag::error_text!(c_compiler_missing)
        );
        std::os::unix::fs::symlink(&cc, "cc").unwrap();
        assert!(select(CrossTarget::HostNative).is_err());
        std::os::unix::fs::symlink(cc, "../tools/cc").unwrap();
        let (driver, args) = select(CrossTarget::HostNative).unwrap();
        assert_eq!(driver, "cc");
        assert!(!args.iter().any(|arg| arg == "-target"));
        assert_eq!(
            select(CrossTarget::LinuxAarch64).unwrap_err(),
            prpl_diag::error_text!(cross_compiler_missing)
        );
        return;
    }

    let path = std::env::var_os("PATH").unwrap();
    let cc = std::env::split_paths(&path)
        .map(|dir| dir.join("cc"))
        .find(|candidate| candidate.is_file())
        .expect("system C compiler");
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    let tools = dir.path().join("tools");
    std::fs::create_dir(&project).unwrap();
    std::fs::create_dir(&tools).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "missing_zig_allows_native_cc_and_rejects_cross_compilation",
        ])
        .current_dir(&project)
        .env("PATH", std::env::join_paths([&project, &tools]).unwrap())
        .env(SYSTEM_CC, cc.canonicalize().unwrap())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}
