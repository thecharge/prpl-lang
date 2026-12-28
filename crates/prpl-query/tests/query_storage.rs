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
        .record_mutant_run(&prpl_query::sqlite_store::MutantRunRecord {
            mut_id: "m1",
            unit: "prpl-check",
            closure_digest: &closure_a,
            compiler_digest: "comp-1",
            status: "killed",
            killer: "test_foo",
            total_ns: 500,
        })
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

#[test]
fn repo_indexer_gates_and_incremental_unload_cover_violations_and_recovery() {
    use prpl_query::SqliteHyperGraph;
    use prpl_query::mutate_engine::resolve_base_rev;
    use prpl_query::repo_index::{index_repo, run_quality_gates};

    let dir = std::env::temp_dir().join(format!("prpl-query-repo-{}", uuid_v7()));
    fs::create_dir_all(dir.join("crates/demo/src")).unwrap();
    fs::create_dir_all(dir.join("formal")).unwrap();
    fs::create_dir_all(dir.join("security")).unwrap();
    fs::create_dir_all(dir.join("tooling/standards")).unwrap();
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let root_manifest = fs::read_to_string(repo_root.join("Cargo.toml")).unwrap();
    let crate_manifest =
        fs::read_to_string(repo_root.join("crates/prpl-query/Cargo.toml")).unwrap();
    fs::write(dir.join("Cargo.toml"), &root_manifest).unwrap();
    fs::write(dir.join("crates/demo/Cargo.toml"), &crate_manifest).unwrap();
    fs::write(
        dir.join("crates/demo/src/lib.rs"),
        "pub fn ok(x: i64) -> i64 { if x > 0 { x + 1 } else { 0 } }\n",
    )
    .unwrap();
    fs::write(dir.join("formal/proof.smt2"), "(check-sat)\n").unwrap();
    fs::write(
        dir.join("security/stride.toml"),
        "[Spoofing]\ntest_s1 = \"test\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("tooling/standards/ownership.toml"),
        "[complexity]\nvendor = []\n",
    )
    .unwrap();

    let db_path = dir.join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).unwrap();

    // Cold index + clean gates
    let first = index_repo(&mut store, &dir).unwrap();
    assert!(first.updated >= 2);
    let clean = run_quality_gates(&store, &dir, "comp-test").unwrap();
    assert!(clean.passed, "{:?}", clean.violations);
    assert!(clean.formal_artifacts >= 1);

    // Incremental re-index skips unchanged files
    let second = index_repo(&mut store, &dir).unwrap();
    assert_eq!(second.updated, 0);
    assert!(second.skipped >= 2);

    // Inject >1000-line file + missing unsafe_code = "forbid" -> gates MUST fail
    let big = "pub fn f() {}\n".repeat(1005);
    fs::write(dir.join("crates/demo/src/big.rs"), big).unwrap();
    let without_lints = crate_manifest.replace("[lints]\nworkspace = true", "");
    fs::write(dir.join("crates/demo/Cargo.toml"), &without_lints).unwrap();
    let third = index_repo(&mut store, &dir).unwrap();
    assert!(third.updated >= 1);
    let failed = run_quality_gates(&store, &dir, "comp-test").unwrap();
    assert!(!failed.passed);
    assert!(failed.violations.iter().any(|v| v.rule == "max_file_lines"));
    assert!(failed.violations.iter().any(|v| v.rule == "unsafe_forbid"));

    // Delete big.rs + restore workspace lints -> unload + recovery
    fs::remove_file(dir.join("crates/demo/src/big.rs")).unwrap();
    fs::write(dir.join("crates/demo/Cargo.toml"), &crate_manifest).unwrap();
    let fourth = index_repo(&mut store, &dir).unwrap();
    assert!(fourth.unloaded >= 1);
    let recovered = run_quality_gates(&store, &dir, "comp-test").unwrap();
    assert!(recovered.passed, "{:?}", recovered.violations);

    let stats = store.stats().unwrap();
    assert!(stats.nodes > 0 && stats.edges > 0 && stats.incidence > 0);
    assert_eq!(resolve_base_rev(&dir), "origin/main");

    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn graph_gates_reject_fn_metrics_env_reads_and_vendor_digest_mismatch() {
    use prpl_query::SqliteHyperGraph;
    use prpl_query::repo_index::{index_repo, run_quality_gates};

    let dir = std::env::temp_dir().join(format!("prpl-query-neg-{}", uuid_v7()));
    fs::create_dir_all(dir.join("crates/demo/src")).unwrap();
    fs::create_dir_all(dir.join("formal")).unwrap();
    fs::create_dir_all(dir.join("security")).unwrap();
    fs::create_dir_all(dir.join("tooling/standards")).unwrap();
    fs::create_dir_all(dir.join("web/vendor")).unwrap();

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        fs::read_to_string(repo_root.join("Cargo.toml")).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("crates/demo/Cargo.toml"),
        fs::read_to_string(repo_root.join("crates/prpl-query/Cargo.toml")).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("formal/proof.smt2"), "(check-sat)\n").unwrap();
    fs::write(
        dir.join("security/stride.toml"),
        "[Spoofing]\ntest_s1 = \"test\"\n",
    )
    .unwrap();

    let mut long_fn = String::from("pub fn too_long() -> i64 {\n    let mut x = 0;\n");
    for _ in 0..85 {
        long_fn.push_str("    x += 1;\n");
    }
    long_fn.push_str("    x\n}\n");
    let deep_nest = "pub fn too_deep(a: bool) -> i64 {\n    if a {\n        if a {\n            if a {\n                if a {\n                    if a {\n                        return 1;\n                    }\n                }\n            }\n        }\n    }\n    0\n}\n";
    let env_bad = "pub fn bad_env() -> Option<String> { std::env::var(\"UNREVIEWED_KEY\").ok() }\n";
    fs::write(
        dir.join("crates/demo/src/violations.rs"),
        format!("{long_fn}{deep_nest}{env_bad}"),
    )
    .unwrap();
    fs::write(dir.join("web/vendor/lib.js"), "function x() {}\n").unwrap();
    fs::write(
        dir.join("web/bad.js"),
        "function complex(x) {\n  if (x == 1 || x == 2 || x == 3 || x == 4 || x == 5 || x == 6 || x == 7 || x == 8 || x == 9 || x == 10 || x == 11 || x == 12 || x == 13 || x == 14 || x == 15 || x == 16) { return 1; }\n  return 0;\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("tooling/standards/ownership.toml"),
        "[[complexity.vendor]]\nscope = \"web/vendor/lib.js\"\nsha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\n",
    )
    .unwrap();

    let mut store = SqliteHyperGraph::open(&dir.join("graph.sqlite")).unwrap();
    let _ = index_repo(&mut store, &dir).unwrap();
    let neg = run_quality_gates(&store, &dir, "comp-test").unwrap();
    assert!(!neg.passed);
    let adv = prpl_query::repo_index::collect_heuristic_fn_advisories(&store, &dir).unwrap();
    let rules: std::collections::BTreeSet<&str> = neg
        .violations
        .iter()
        .chain(adv.iter())
        .map(|v| v.rule.as_str())
        .collect();
    for expected in [
        "max_fn_lines",
        "max_nesting",
        "max_cc",
        "unreviewed_env_read",
        "vendor_digest_mismatch",
    ] {
        assert!(rules.contains(expected), "missing {expected}: {rules:?}");
    }

    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mutastic_report_parsing_and_sqlite_gc_cover_all_statuses() {
    use prpl_query::SqliteHyperGraph;
    use prpl_query::mutate_engine::{parse_mutastic_report, run_bundled_mutations};

    let dir = std::env::temp_dir().join(format!("prpl-query-mut-{}", uuid_v7()));
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).unwrap();

    let report_path = dir.join("demo.json");
    fs::write(
        &report_path,
        r#"{
  "files": {
    "src/lib.rs": {
      "mutants": [
        {"id": "1", "status": "Killed", "killedBy": ["unit::test_a"]},
        {"id": "2", "status": "Survived"},
        {"id": "3", "status": "Timeout"},
        {"id": "4", "status": "Ignored"},
        {"id": "5", "status": "CompileError"},
        {"id": "6", "status": "NoCoverage"}
      ]
    },
    "src/empty.rs": {}
  }
}"#,
    )
    .unwrap();

    let (total, killed, survived, timeout) =
        parse_mutastic_report(&store, &report_path, "demo", "closure-1", "comp-1").unwrap();
    assert_eq!((total, killed, survived, timeout), (3, 1, 1, 1));
    assert!(
        store
            .check_mutant_killed("demo:src/lib.rs:1", "closure-1", "comp-1")
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .check_mutant_killed("demo:src/lib.rs:2", "closure-1", "comp-1")
            .unwrap()
            .is_none()
    );

    let bad_path = dir.join("bad.json");
    fs::write(&bad_path, "{not json").unwrap();
    assert!(parse_mutastic_report(&store, &bad_path, "demo", "closure-1", "comp-1").is_err());

    let stats = store.stats().unwrap();
    assert_eq!(stats.mutant_runs, 3);
    assert_eq!(stats.mutants_killed, 1);
    assert_eq!(stats.mutants_survived, 1);

    // Gate cache hit/miss and stale run GC
    store
        .record_gate_run("gate-demo", "in-1", "comp-1", "ok", 10, 5_000_000)
        .unwrap();
    assert!(
        store
            .check_gate_cached("gate-demo", "in-1", "comp-1")
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .check_gate_cached("gate-demo", "in-2", "comp-1")
            .unwrap()
            .is_none()
    );
    let _ = store.gc_stale_edges("comp-2").unwrap();
    assert!(
        store
            .check_gate_cached("gate-demo", "in-1", "comp-1")
            .unwrap()
            .is_none()
    );

    // Clean non-git dir yields 0 dirty crates and passes
    let camp = run_bundled_mutations(&store, &dir, "origin/main", "comp-2", 2, 80.0).unwrap();
    assert!(camp.passed && camp.crates.is_empty());

    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cross_process_sqlite_hydration_skips_smt_and_cgu() {
    use prpl_query::SqliteHyperGraph;

    let dir = std::env::temp_dir().join(format!("prpl-query-hyd-{}", uuid_v7()));
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).unwrap();

    // Cross-process SQLite query memo hydration skips Z3 SMT and CGU codegen (Task 5.4)
    let mut db1 = prpl_query::QueryDb::new("comp-hydration");
    let (_, s1) = prpl_query::pipeline::eval_smt_obligation(
        &mut db1,
        "obl:clamp",
        "ir-1",
        "z3-1",
        10,
        || b"PROVED".to_vec(),
    );
    assert_eq!(s1, prpl_query::QueryStatus::RedChanged);
    let (_, c1) =
        prpl_query::pipeline::eval_cgu(&mut db1, "cgu:main", "opt-1", "x86_64", "c11", 20, || {
            b"OBJ".to_vec()
        });
    assert_eq!(c1, prpl_query::QueryStatus::RedChanged);
    db1.persist_to_sqlite(&mut store).unwrap();

    let mut db2 = prpl_query::QueryDb::new("comp-hydration");
    let hydrated = db2.hydrate_from_sqlite(&store).unwrap();
    assert!(hydrated >= 2);
    let mut smt_ran = false;
    let (_, s2) = prpl_query::pipeline::eval_smt_obligation(
        &mut db2,
        "obl:clamp",
        "ir-1",
        "z3-1",
        10,
        || {
            smt_ran = true;
            b"SHOULD_NOT_RUN".to_vec()
        },
    );
    assert_eq!(s2, prpl_query::QueryStatus::GreenHit);
    assert!(!smt_ran, "hydrated SQLite memo must skip Z3 SMT");

    let mut cgu_ran = false;
    let (_, c2) =
        prpl_query::pipeline::eval_cgu(&mut db2, "cgu:main", "opt-1", "x86_64", "c11", 20, || {
            cgu_ran = true;
            b"SHOULD_NOT_RUN".to_vec()
        });
    assert_eq!(c2, prpl_query::QueryStatus::GreenHit);
    assert!(!cgu_ran, "hydrated SQLite memo must skip unchanged CGU");

    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn corrupt_sqlite_file_recovers_fail_closed() {
    let dir = std::env::temp_dir().join(format!("prpl-query-corrupt-{}", uuid_v7()));
    let db_path = dir.join("hypergraph.sqlite");
    fs::create_dir_all(&dir).unwrap();
    fs::write(&db_path, b"NOT A VALID SQLITE DATABASE BYTES!!!").unwrap();
    let mut g = HyperGraph::new();
    g.add_edge(
        &["pass:check", "file:corrupt_test.prpl", "status:ok"],
        1,
        77,
    );
    flush_to_sqlite(&g, &db_path).expect("must recover from corrupt sqlite file");
    let header = fs::read(&db_path).unwrap();
    assert!(header.starts_with(b"SQLite format 3\0"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn queries_closure_and_cached_mutation_campaign() {
    use prpl_query::SqliteHyperGraph;
    use prpl_query::mutate_engine::{resolve_base_rev, run_bundled_mutations};
    use std::process::Command;

    let dir = std::env::temp_dir().join(format!("prpl-query-cov-{}", uuid_v7()));
    fs::create_dir_all(dir.join("crates/alpha/src")).unwrap();
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::write(dir.join("crates/alpha/src/lib.rs"), "pub fn a() {}\n").unwrap();
    fs::write(
        dir.join("scripts/release_base.toml"),
        "commit = \"HEAD~1\"\n",
    )
    .unwrap();
    assert_eq!(resolve_base_rev(&dir), "HEAD~1");

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    fs::write(
        dir.join("crates/alpha/Cargo.toml"),
        fs::read_to_string(repo_root.join("crates/prpl-query/Cargo.toml")).unwrap(),
    )
    .unwrap();

    // Initialize a tiny 2-commit git repo so changed_crates_since finds `alpha`
    let git = |args: &[&str]| {
        Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap()
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "test@prpl.dev"]);
    git(&["config", "user.name", "test"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "init"]);
    fs::write(
        dir.join("crates/alpha/src/lib.rs"),
        "pub fn a() -> i64 { 1 }\n",
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "edit"]);

    let mut store = SqliteHyperGraph::open(&dir.join("graph.sqlite")).unwrap();
    prpl_query::repo_index::index_repo(&mut store, &dir).unwrap();
    let d1 = SqliteHyperGraph::paths_closure_digest(
        &dir,
        &[
            "crates".to_string(),
            "scripts/release_base.toml".to_string(),
        ],
    )
    .unwrap();
    assert_eq!(d1.len(), 64);

    // Pre-cache `mut_bundle:alpha` so run_bundled_mutations exercises the cache-hit path
    let closure = store.crate_closure_digest("alpha").unwrap();
    store
        .record_gate_run("mut_bundle:alpha", &closure, "comp-1", "ok", 1, 10)
        .unwrap();
    let report = run_bundled_mutations(&store, &dir, "HEAD~1", "comp-1", 2, 80.0).unwrap();
    assert!(report.passed);
    assert_eq!(report.crates.len(), 1);
    assert!(report.crates[0].cached);
    assert!(store.stored_file_sha("file:missing.rs").unwrap().is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn multilang_metrics_secrets_stride_formal_and_unsafe_gates_are_enforced() {
    use prpl_query::SqliteHyperGraph;
    use prpl_query::repo_index::{index_repo, run_quality_gates};

    let dir = std::env::temp_dir().join(format!("prpl-query-ml-{}", uuid_v7()));
    fs::create_dir_all(dir.join("crates/demo/src")).unwrap();
    fs::create_dir_all(dir.join("runtime/c11")).unwrap();
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::create_dir_all(dir.join("web")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        prpl_test_support::minimal_workspace_manifest(&["crates/demo"]),
    )
    .unwrap();
    fs::write(
        dir.join("crates/demo/Cargo.toml"),
        prpl_test_support::minimal_manifest("demo", "0.1.0"),
    )
    .unwrap();
    fs::write(
        dir.join("crates/demo/src/lib.rs"),
        "pub fn ok(x: i64) -> i64 { if x > 0 && x < 10 { x + 1 } else { 0 } }\nconst KEY: &str = \"AKIA1234567890ABCDEF\";\n",
    )
    .unwrap();
    fs::write(
        dir.join("runtime/c11/helper.c"),
        "static int add_c(int a, int b) {\n    if (a > 0 || b > 0) { return a + b; }\n    return 0;\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("scripts/tool.py"),
        "def py_fn(x):\n    if x > 0:\n        return x\n    return 0\n",
    )
    .unwrap();
    fs::write(
        dir.join("web/app.ts"),
        "export const run = (x: number) => {\n  if (x > 0) { return x; }\n  return 0;\n};\n",
    )
    .unwrap();

    let mut store = SqliteHyperGraph::open(&dir.join("graph.sqlite")).unwrap();
    let idx = index_repo(&mut store, &dir).unwrap();
    assert!(idx.updated >= 4);
    let stats = store.stats().unwrap();
    assert!(stats.indexed_files >= 4);
    assert!(stats.nodes > 0 && stats.edges > 0);

    let report = run_quality_gates(&store, &dir, "comp-ml").unwrap();
    assert!(!report.passed);
    let rules: std::collections::BTreeSet<&str> =
        report.violations.iter().map(|v| v.rule.as_str()).collect();
    for expected in [
        "secret",
        "unsafe_forbid",
        "stride_inventory",
        "formal_inventory",
    ] {
        assert!(rules.contains(expected), "missing {expected}: {rules:?}");
    }
    let _ = fs::remove_dir_all(&dir);
}
