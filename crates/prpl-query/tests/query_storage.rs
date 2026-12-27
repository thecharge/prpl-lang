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
fn embedded_sqlite_works_without_external_sqlite_or_python_binaries() {
    use prpl_query::SqliteHyperGraph;
    let dir = std::env::temp_dir().join(format!("prpl-query-embedded-{}", uuid_v7()));
    fs::create_dir(&dir).unwrap();
    let db_path = dir.join("hypergraph.sqlite");

    let mut store = SqliteHyperGraph::open(&db_path).unwrap();
    store
        .record_edge(&["idx:dep", "crate:prpl-cli", "crate:prpl-check"], 1, 0)
        .unwrap();
    store
        .record_edge(
            &[
                "idx:file",
                "file:crates/prpl-check/src/lib.rs",
                "lang:rust",
                "crate:prpl-check",
                "file_sha:abc123",
                "loc_bucket:ok",
            ],
            10,
            0,
        )
        .unwrap();

    let affected = store
        .query_affected(&["crates/prpl-check/src/lib.rs".to_string()])
        .unwrap();
    assert_eq!(affected, vec!["crate:prpl-check", "crate:prpl-cli"]);

    let closure_a = store.crate_closure_digest("prpl-cli").unwrap();
    let closure_b = store.crate_closure_digest("prpl-cli").unwrap();
    assert_eq!(closure_a, closure_b);

    assert!(
        store
            .check_gate_cached("gate-rust", &closure_a, "comp-1")
            .unwrap()
            .is_none()
    );
    store
        .record_gate_run("gate-rust", &closure_a, "comp-1", "ok", 42, 12345)
        .unwrap();
    assert_eq!(
        store
            .check_gate_cached("gate-rust", &closure_a, "comp-1")
            .unwrap(),
        Some(12345)
    );

    store
        .record_mutant_run(
            "m1",
            "prpl-check",
            &closure_a,
            "comp-1",
            "killed",
            "test_foo",
            500,
        )
        .unwrap();
    assert_eq!(
        store
            .check_mutant_killed("m1", &closure_a, "comp-1")
            .unwrap()
            .as_deref(),
        Some("killer:test_foo")
    );

    let (removed_edges, _) = store.gc_stale_edges("comp-2").unwrap();
    assert!(removed_edges >= 2);
    assert!(
        store
            .check_gate_cached("gate-rust", &closure_a, "comp-1")
            .unwrap()
            .is_none()
    );

    fs::remove_dir_all(dir).unwrap();
}
