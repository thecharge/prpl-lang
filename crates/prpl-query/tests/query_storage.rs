//! Exercise graph storage at the package boundary, with an isolated environment per child.
#![cfg(not(target_arch = "wasm32"))]

use prpl_constants::{
    CACHE_DIR_ENV,
    env::{HOME, NO_CACHE, XDG_CACHE_HOME},
};
use prpl_query::{
    HyperGraph, current_exe_sha256, default_hypergraph_path, flush_to_sqlite, uuid_v7,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn compiler_identity_is_the_digest_of_the_running_file() {
    let bytes = fs::read(std::env::current_exe().unwrap()).unwrap();
    let expected = format!("{:x}", Sha256::digest(bytes));
    let actual = current_exe_sha256();
    assert_eq!(actual, expected);
    assert!(std::ptr::eq(actual, current_exe_sha256()));
}

#[test]
fn cache_precedence_and_empty_values() {
    const CASE: &str = "PRPL_TEST_QUERY_PATH";
    if let Ok(expected) = std::env::var(CASE) {
        let path = default_hypergraph_path();
        assert_eq!(
            path.as_deref(),
            (!expected.is_empty()).then(|| Path::new(&expected))
        );
        return;
    }
    for (disabled, custom, xdg, home, expected) in [
        ("1", "custom", "xdg", "home", ""),
        ("0", "custom", "xdg", "home", "custom/hypergraph.sqlite"),
        ("", "", "xdg", "home", "xdg/prpl/hypergraph.sqlite"),
        ("", "", "", "home", "home/.cache/prpl/hypergraph.sqlite"),
        ("", "", "", "", ""),
    ] {
        let run = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "cache_precedence_and_empty_values"])
            .envs([
                (CASE, expected),
                (NO_CACHE, disabled),
                (CACHE_DIR_ENV, custom),
                (XDG_CACHE_HOME, xdg),
                (HOME, home),
            ])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&run.stdout);
        assert!(
            run.status.success() && stdout.contains("test result: ok. 1 passed;"),
            "{expected}: {stdout}"
        );
    }
}

#[test]
fn sqlite_new_parent_repeat_writes_and_schema_errors() {
    let root = std::env::temp_dir().join(format!("prpl-query-{}", uuid_v7()));
    let file = root.join("nested").join("profile.sqlite");
    let mut graph = HyperGraph::new();
    graph.add_edge(&["pass:check", "file:one", "pass:check"], 4, 71);
    flush_to_sqlite(&graph, &file).unwrap();
    flush_to_sqlite(&graph, &file).unwrap();
    let query = |sql: &str| {
        let output = Command::new("python3")
            .args([
                "-B",
                "-c",
                r#"
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    for row in db.execute(sys.argv[2]):
        print(*row, sep="|")
"#,
            ])
            .arg(&file)
            .arg(sql)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(
        query(
            "SELECT samples,total_ns,position,CAST(key AS TEXT) FROM edges JOIN incidence ON edges.id=edge_id JOIN nodes ON nodes.id=node_id ORDER BY position"
        ),
        "4|71|0|pass:check\n4|71|1|file:one\n4|71|2|pass:check\n"
    );
    query("ALTER TABLE nodes RENAME COLUMN key TO reserved;");
    let before = fs::read(&file).unwrap();
    let error = flush_to_sqlite(&graph, &file).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Other);
    assert_eq!(before, fs::read(&file).unwrap());
    assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    query("ALTER TABLE nodes RENAME COLUMN reserved TO key;");
    flush_to_sqlite(&graph, &file).unwrap();
    assert_eq!(query("SELECT COUNT(*) FROM incidence"), "3\n");
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn corrupt_symlinks_and_blocked_parents_keep_their_contents() {
    let dir = std::env::temp_dir().join(format!("prpl-query-{}", uuid_v7()));
    fs::create_dir(&dir).unwrap();
    let image = dir.join("external");
    let link = dir.join("alias");
    let bytes = b"corrupt profile - preserve for diagnostics";
    fs::write(&image, bytes).unwrap();
    std::os::unix::fs::symlink(&image, &link).unwrap();
    let graph = HyperGraph::new();
    assert!(flush_to_sqlite(&graph, &image.join("profile")).is_err());
    let err = flush_to_sqlite(&graph, &link).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert!(link.is_symlink());
    assert_eq!(fs::read(&image).unwrap(), bytes);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    #[cfg(target_os = "linux")]
    {
        // The database fits a 255-byte component. Its UUID backup name does not.
        let long = dir.join(format!("{}.sqlite", "p".repeat(220)));
        fs::write(&long, bytes).unwrap();
        let err = flush_to_sqlite(&graph, &long).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidFilename);
        assert_eq!(fs::read(&long).unwrap(), bytes);
        let short = dir.join("short.sqlite");
        fs::rename(long, &short).unwrap();
        flush_to_sqlite(&graph, &short).unwrap();
        assert!(fs::read(short).unwrap().starts_with(b"SQLite format 3\0"));
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[cfg(unix)]
fn driver_rejection_is_not_silently_retried_with_a_different_driver() {
    use std::os::unix::fs::PermissionsExt;
    const CHILD: &str = "PRPL_QUERY_DRIVER_TEST";
    if std::env::var_os(CHILD).is_some() {
        let mut graph = HyperGraph::new();
        graph.add_edge(&["pass:check", &"x".repeat(256 * 1024)], 1, 1);
        let err = flush_to_sqlite(&graph, Path::new("profile.sqlite")).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::Other);
        assert!(err.to_string().contains("database is locked"), "{err}");
        // The file can disappear after the driver reports corruption.
        let gone = Path::new("vanished.sqlite");
        let err = flush_to_sqlite(&graph, gone).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        assert!(!gone.exists());
        return;
    }
    let dir = std::env::temp_dir().join(format!("prpl-query-{}", uuid_v7()));
    fs::create_dir(&dir).unwrap();
    let tool = dir.join("sqlite3");
    fs::write(
        &tool,
        r#"#!/bin/sh
test "$1" = "-bail" || exit 3
case "$2" in
    profile.sqlite) echo 'database is locked' >&2 ;;
    vanished.sqlite) echo 'database disk image is malformed' >&2 ;;
    *) exit 3 ;;
esac
exit 1
"#,
    )
    .unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "driver_rejection_is_not_silently_retried_with_a_different_driver",
        ])
        .current_dir(&dir)
        .env(CHILD, "1")
        .env(prpl_constants::env::PATH, &dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}"
    );
    assert!(!dir.join("profile.sqlite").exists());
    fs::remove_dir_all(dir).unwrap();
}
