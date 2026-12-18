//! Build a temporary local registry fixture.
use std::fs;

pub(super) fn create_demo_package(pkg_dir: &std::path::Path) -> &'static str {
    fs::create_dir_all(pkg_dir).expect("mkdir pkg");
    let manifest = include_str!("../fixtures/manifests/publish-demo.toml");
    fs::write(pkg_dir.join("pkg.toml"), manifest).expect("write pkg.toml");
    fs::write(
        pkg_dir.join("lib.prpl"),
        "export type Score = int\nexport fn double(x: int): int { return x * 2 }\n",
    )
    .expect("write lib.prpl");
    fs::write(
        pkg_dir.join("lib_test.prpl"),
        "test \"basic\" { assert(1 + 1 == 2) }\n",
    )
    .expect("write lib_test.prpl");
    manifest
}
