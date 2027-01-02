#![forbid(unsafe_code)]
//! End-to-end CLI tests covering `prpl graph` subcommands, flags, JSON/plain modes, and errors.

use prpl_test_support::{TempWorkspace, minimal_manifest, minimal_workspace_manifest};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const CLONE_FIXTURE_LIB: &str = "\
#![forbid(unsafe_code)]

pub fn alpha_sum(a: i64, b: i64, c: i64) -> i64 {
    let first = a + b;
    let second = first * c;
    if second > 10 {
        second - a
    } else {
        second + b
    }
}

pub fn beta_sum(x: i64, y: i64, z: i64) -> i64 {
    let first = x + y;
    let second = first * z;
    if second > 10 {
        second - x
    } else {
        second + y
    }
}

pub fn gamma_sum(a: i64, b: i64, c: i64) -> i64 {
    let first = a + b;
    let second = first * c;
    let third = second + 1;
    if third > 10 {
        third - a
    } else {
        third + b
    }
}
";

fn prpl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prpl"))
}

fn run_graph(dir: &Path, args: &[&str]) -> Output {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("graph");
    full.extend_from_slice(args);
    Command::new(prpl_bin())
        .current_dir(dir)
        .args(&full)
        .output()
        .expect("spawn prpl graph")
}

fn run_graph_ok(dir: &Path, args: &[&str]) -> String {
    let out = run_graph(dir, args);
    assert!(
        out.status.success(),
        "graph {args:?} failed ({:?}): {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn run_graph_json(dir: &Path, args: &[&str]) -> Value {
    let stdout = run_graph_ok(dir, args);
    serde_json::from_str(&stdout)
        .unwrap_or_else(|err| panic!("graph {args:?} invalid JSON ({err}): {stdout}"))
}

fn setup_workspace(prefix: &str, with_inventories: bool) -> (TempWorkspace, PathBuf) {
    let ws = TempWorkspace::new(prefix);
    let root_manifest = format!(
        "{}\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&["crates/demo"])
    );
    let crate_manifest = format!(
        "{}\n[lints]\nworkspace = true\n",
        minimal_manifest("demo", "0.1.0")
    );
    ws.write_file("Cargo.toml", &root_manifest);
    ws.write_file("crates/demo/Cargo.toml", &crate_manifest);
    ws.write_file("crates/demo/src/lib.rs", CLONE_FIXTURE_LIB);
    ws.write_file(
        "tooling/standards/ownership.toml",
        "[complexity]\nvendor = []\n",
    );
    ws.write_file(
        "tooling/standards/parity_matrix.toml",
        "[parity]\nrequire_recorded_runs = false\nbackends = []\n",
    );
    if with_inventories {
        ws.write_file("formal/p.smt2", "(check-sat)\n");
        ws.write_file("security/stride.toml", "[S]\nt = \"ok\"\n");
    }
    let db = ws.path().join("custom_graph.sqlite");
    (ws, db)
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[test]
fn graph_help_flags_exit_zero_and_print_usage() {
    let (ws, _) = setup_workspace("graph_help", true);
    for flag in ["--help", "-h", "help"] {
        let out = run_graph(ws.path(), &[flag]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "expected exit 0 for `prpl graph {flag}`, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("Usage: prpl graph")
                && stdout.contains("gates [--strict]")
                && stdout.contains("policy [list|check|test|explain|enable|disable]"),
            "unexpected help stdout for `{flag}`: {stdout}"
        );
    }
}

#[test]
fn graph_usage_and_unknown_subcommand_return_compile_exit() {
    let (ws, _) = setup_workspace("graph_usage", true);

    let missing = run_graph(ws.path(), &[]);
    assert_eq!(missing.status.code(), Some(3));
    assert!(!missing.stderr.is_empty());

    let unknown = run_graph(ws.path(), &["nonexistent"]);
    assert_eq!(unknown.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&unknown.stderr).contains("nonexistent"),
        "expected unknown subcommand name in stderr"
    );
}

#[test]
fn graph_index_and_status_plain_and_json() {
    let (ws, db) = setup_workspace("graph_idx_status", true);
    let db_str = db.to_str().unwrap();

    let plain_idx = run_graph_ok(ws.path(), &["index", "--db", db_str]);
    assert!(db.exists(), "--db path must be created");
    assert!(!plain_idx.trim().is_empty());
    assert!(serde_json::from_str::<Value>(&plain_idx).is_err());

    let json_idx = run_graph_json(ws.path(), &["index", "--db", db_str, "--json"]);
    assert!(json_idx["scanned"].as_u64().unwrap_or(0) >= 1);

    run_graph_ok(
        ws.path(),
        &["cache-record", "--db", db_str, "demo-gate", "dig-1", "ok"],
    );

    let plain_status = run_graph_ok(ws.path(), &["status", "--db", db_str]);
    assert!(plain_status.contains("demo-gate"));
    assert!(plain_status.contains("OK"));
    assert!(serde_json::from_str::<Value>(&plain_status).is_err());

    let json_status = run_graph_json(ws.path(), &["status", "--db", db_str, "--json"]);
    assert!(json_status["nodes"].as_u64().unwrap_or(0) > 0);
    assert!(json_status["indexed_files"].as_u64().unwrap_or(0) >= 1);
    assert!(json_status["gate_runs"].as_u64().unwrap_or(0) >= 1);
}

#[test]
fn graph_gates_pass_and_fail_plain_and_json() {
    let (clean_ws, clean_db) = setup_workspace("graph_gates_pass", true);
    let clean_db_str = clean_db.to_str().unwrap();
    run_graph_ok(clean_ws.path(), &["index", "--db", clean_db_str]);

    let pass_plain = run_graph_ok(clean_ws.path(), &["gates", "--db", clean_db_str]);
    assert!(!pass_plain.trim().is_empty());
    assert!(serde_json::from_str::<Value>(&pass_plain).is_err());

    let pass_json = run_graph_json(clean_ws.path(), &["gates", "--db", clean_db_str, "--json"]);
    assert_eq!(pass_json["passed"].as_bool(), Some(true));
    assert_eq!(pass_json["violations"].as_array().map(Vec::len), Some(0));

    let (fail_ws, fail_db) = setup_workspace("graph_gates_fail", false);
    let fail_db_str = fail_db.to_str().unwrap();
    run_graph_ok(fail_ws.path(), &["index", "--db", fail_db_str]);

    let fail_plain = run_graph(fail_ws.path(), &["gates", "--db", fail_db_str]);
    assert_eq!(fail_plain.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&fail_plain.stderr).contains("stride_inventory"));

    let fail_json_out = run_graph(fail_ws.path(), &["gates", "--db", fail_db_str, "--json"]);
    assert_eq!(fail_json_out.status.code(), Some(1));
    let fail_json: Value =
        serde_json::from_slice(&fail_json_out.stdout).expect("failing gates JSON");
    assert_eq!(fail_json["passed"].as_bool(), Some(false));
    assert!(fail_json["violations"].as_array().map_or(0, Vec::len) >= 2);
}

#[test]
fn graph_clones_filters_by_kind_similarity_and_limit() {
    let (ws, db) = setup_workspace("graph_clones", true);
    let db_str = db.to_str().unwrap();
    run_graph_ok(ws.path(), &["index", "--db", db_str]);

    let t2 = run_graph_json(
        ws.path(),
        &["clones", "--db", db_str, "--kind", "type2", "--json"],
    );
    let t2_arr = t2.as_array().expect("type2 array");
    assert!(!t2_arr.is_empty(), "expected Type-2 clone cluster");
    assert!(t2_arr.iter().all(|c| c["kind"] == "type2"));

    let t3_loose = run_graph_json(
        ws.path(),
        &[
            "clones",
            "--db",
            db_str,
            "--kind",
            "type3",
            "--min-sim",
            "0.4",
            "--json",
        ],
    );
    let t3_arr = t3_loose.as_array().expect("type3 array");
    assert!(!t3_arr.is_empty(), "expected Type-3 clone cluster");
    assert!(t3_arr.iter().all(|c| c["kind"] == "type3"));

    let t3_strict = run_graph_json(
        ws.path(),
        &[
            "clones",
            "--db",
            db_str,
            "--kind",
            "type3",
            "--min-sim",
            "0.99999",
            "--json",
        ],
    );
    assert!(t3_strict.as_array().expect("strict array").len() < t3_arr.len());

    let limited = run_graph_json(
        ws.path(),
        &[
            "clones",
            "--db",
            db_str,
            "--kind",
            "type3",
            "--min-sim",
            "0.4",
            "--limit",
            "1",
            "--json",
        ],
    );
    assert!(t3_arr.len() >= 2, "expected >= 2 Type-3 pairs before limit");
    assert_eq!(limited.as_array().expect("limited array").len(), 1);

    let plain = run_graph_ok(ws.path(), &["clones", "--db", db_str]);
    assert!(plain.contains("type2"));
    assert!(serde_json::from_str::<Value>(&plain).is_err());
}

#[test]
fn graph_supply_chain_and_triage_plain_and_json() {
    let (ws, db) = setup_workspace("graph_sc_triage", false);
    let db_str = db.to_str().unwrap();
    run_graph_ok(ws.path(), &["index", "--db", db_str]);

    let sc_plain = run_graph_ok(ws.path(), &["supply-chain", "--db", db_str]);
    assert!(!sc_plain.trim().is_empty());
    assert!(serde_json::from_str::<Value>(&sc_plain).is_err());

    let sc_json = run_graph_json(ws.path(), &["supply-chain", "--db", db_str, "--json"]);
    assert!(sc_json["external_crates"].is_u64());
    assert!(sc_json["c11_sink_files"].is_u64());
    assert!(sc_json["c11_sink_edges"].is_u64());
    assert!(sc_json["top_c11_files"].is_array());

    let triage_json = run_graph_json(ws.path(), &["triage", "--db", db_str, "--json"]);
    let entries = triage_json.as_array().expect("triage array");
    assert!(entries.len() >= 2, "expected >= 2 exact_gate entries");
    assert_eq!(entries[0]["source"].as_str(), Some("exact_gate"));

    let triage_lim = run_graph_json(
        ws.path(),
        &["triage", "--db", db_str, "--limit", "1", "--json"],
    );
    assert_eq!(triage_lim.as_array().expect("limited triage").len(), 1);

    let triage_plain = run_graph_ok(ws.path(), &["triage", "--db", db_str]);
    assert!(triage_plain.contains("exact_gate"));
    assert!(serde_json::from_str::<Value>(&triage_plain).is_err());
}

#[test]
fn graph_affected_closure_and_gc() {
    let (ws, db) = setup_workspace("graph_aff_clos_gc", true);
    let db_str = db.to_str().unwrap();
    run_graph_ok(ws.path(), &["index", "--db", db_str]);

    let affected = run_graph_ok(
        ws.path(),
        &["affected", "--db", db_str, "file:crates/demo/src/lib.rs"],
    );
    assert!(!affected.trim().is_empty());

    let path_digest = run_graph_ok(
        ws.path(),
        &["closure", "--db", db_str, "crates/demo/src/lib.rs"],
    );
    assert!(is_sha256_hex(path_digest.trim()), "got: {path_digest}");

    let crate_digest = run_graph_ok(ws.path(), &["closure", "--db", db_str, "crate:demo"]);
    assert!(is_sha256_hex(crate_digest.trim()), "got: {crate_digest}");

    let missing_out = Command::new(prpl_bin())
        .current_dir(ws.path())
        .args([
            "graph",
            "closure",
            "--db",
            db_str,
            "nonexistent_path_fail_closed",
        ])
        .output()
        .expect("run closure missing");
    assert!(
        !missing_out.status.success(),
        "closure must fail closed on nonexistent path"
    );

    let multi_digest = run_graph_ok(
        ws.path(),
        &[
            "closure",
            "--db",
            db_str,
            "Cargo.toml",
            "crates/demo/src/lib.rs",
        ],
    );
    assert!(is_sha256_hex(multi_digest.trim()), "got: {multi_digest}");
    assert_ne!(multi_digest.trim(), path_digest.trim());
    assert_ne!(multi_digest.trim(), crate_digest.trim());

    let gc_out = run_graph_ok(ws.path(), &["gc", "--db", db_str]);
    assert!(!gc_out.trim().is_empty());
}

#[test]
fn graph_cache_check_and_record_hit_miss_and_validation() {
    let (ws, db) = setup_workspace("graph_cache", true);
    let db_str = db.to_str().unwrap();

    let bad_check = run_graph(ws.path(), &["cache-check", "--db", db_str, "only-one"]);
    assert_eq!(bad_check.status.code(), Some(3));

    let bad_rec = run_graph(
        ws.path(),
        &["cache-record", "--db", db_str, "only-gate", "only-dig"],
    );
    assert_eq!(bad_rec.status.code(), Some(3));

    let miss = run_graph(
        ws.path(),
        &["cache-check", "--db", db_str, "g1", "dig-miss"],
    );
    assert_eq!(miss.status.code(), Some(1));

    run_graph_ok(
        ws.path(),
        &[
            "cache-record",
            "--db",
            db_str,
            "g1",
            "dig-hit",
            "ok",
            "7",
            "5000000",
        ],
    );

    let hit = run_graph(ws.path(), &["cache-check", "--db", db_str, "g1", "dig-hit"]);
    assert_eq!(hit.status.code(), Some(0));

    let status = run_graph_json(ws.path(), &["status", "--db", db_str, "--json"]);
    let gate = status["gates"]
        .as_array()
        .expect("gates array")
        .iter()
        .find(|g| g["gate"] == "g1")
        .expect("recorded gate g1");
    assert_eq!(gate["samples"].as_u64(), Some(7));
    assert_eq!(gate["elapsed_ms"].as_u64(), Some(5));
}

#[test]
fn graph_mutate_plain_and_json_options() {
    let (ws, db) = setup_workspace("graph_mutate", true);
    for git_args in [
        &["init", "-q"][..],
        &["config", "user.email", "test@prpl.local"][..],
        &["config", "user.name", "PRPL Test"][..],
        &["add", "-A"][..],
        &["commit", "-q", "-m", "init"][..],
    ] {
        let status = Command::new("git")
            .current_dir(ws.path())
            .args(git_args)
            .status()
            .expect("run git in temp workspace");
        assert!(status.success(), "git {git_args:?} failed");
    }
    let db_str = db.to_str().unwrap();
    run_graph_ok(ws.path(), &["index", "--db", db_str]);

    let json = run_graph_json(
        ws.path(),
        &[
            "mutate",
            "--db",
            db_str,
            "--base",
            "HEAD",
            "--jobs",
            "2",
            "--min-score",
            "80",
            "--prioritize",
            "--json",
        ],
    );
    assert_eq!(json["base_rev"].as_str(), Some("HEAD"));
    assert_eq!(json["passed"].as_bool(), Some(true));

    let plain = run_graph_ok(ws.path(), &["mutate", "--db", db_str, "--base", "HEAD"]);
    assert!(plain.contains("HEAD"));
    assert!(serde_json::from_str::<Value>(&plain).is_err());
}

#[test]
fn graph_unopenable_db_returns_expected_error_codes() {
    let (ws, _) = setup_workspace("graph_bad_db", true);
    let dir_as_db = ws.path().to_str().unwrap();

    let cases: &[&[&str]] = &[
        &["index", "--db", dir_as_db],
        &["gates", "--db", dir_as_db],
        &["mutate", "--db", dir_as_db],
        &["clones", "--db", dir_as_db],
        &["supply-chain", "--db", dir_as_db],
        &["triage", "--db", dir_as_db],
        &["affected", "--db", dir_as_db, "file:crates/demo/src/lib.rs"],
        &["closure", "--db", dir_as_db, "crate:demo"],
        &["cache-record", "--db", dir_as_db, "g", "d", "ok"],
        &["gc", "--db", dir_as_db],
        &["status", "--db", dir_as_db],
        &["propagate", "--db", dir_as_db],
        &["fuzz-targets", "--db", dir_as_db],
        &["fuzz-ingest", "--db", dir_as_db, "trace.json"],
        &["snapshot", "--db", dir_as_db, "s1"],
        &["drift", "--db", dir_as_db, "s1", "s2"],
        &["impact", "--db", dir_as_db, "crate:demo"],
    ];
    for args in cases {
        let out = run_graph(ws.path(), args);
        assert_eq!(
            out.status.code(),
            Some(4),
            "expected EXIT_INTERNAL for {args:?}"
        );
        assert!(!out.stderr.is_empty(), "expected stderr for {args:?}");
    }

    let cache_check = run_graph(ws.path(), &["cache-check", "--db", dir_as_db, "g", "d"]);
    assert_eq!(cache_check.status.code(), Some(1));
}

#[test]
fn graph_fuzz_ingest_validation_and_success() {
    let (ws, db) = setup_workspace("graph_fuzz_ingest", true);
    let db_str = db.to_str().unwrap();
    run_graph_ok(ws.path(), &["index", "--db", db_str]);

    let missing_arg = run_graph(ws.path(), &["fuzz-ingest", "--db", db_str]);
    assert_eq!(missing_arg.status.code(), Some(3));

    let missing_file = run_graph(ws.path(), &["fuzz-ingest", "--db", db_str, "no_such.json"]);
    assert_eq!(missing_file.status.code(), Some(1));

    ws.write_file("bad.json", "{not valid json");
    let bad_path = ws.path().join("bad.json");
    let bad_json = run_graph(
        ws.path(),
        &["fuzz-ingest", "--db", db_str, bad_path.to_str().unwrap()],
    );
    assert_eq!(bad_json.status.code(), Some(1));

    ws.write_file(
        "trace.json",
        r#"[{"target":"fn:crates/demo/src/lib.rs::alpha_sum","status":"crash","branch":"b1","hits":3}]"#,
    );
    let trace_path = ws.path().join("trace.json");
    let ingested = run_graph_ok(
        ws.path(),
        &["fuzz-ingest", "--db", db_str, trace_path.to_str().unwrap()],
    );
    assert!(!ingested.trim().is_empty());
}

#[test]
fn graph_propagate_and_fuzz_targets_plain_and_json() {
    let (ws, db) = setup_workspace("graph_prop_fuzz", true);
    let db_str = db.to_str().unwrap();
    run_graph_ok(ws.path(), &["index", "--db", db_str]);
    ws.write_file(
        "trace.json",
        r#"[{"target":"fn:crates/demo/src/lib.rs::alpha_sum","status":"crash","branch":"b1","hits":3}]"#,
    );
    let trace_path = ws.path().join("trace.json");
    run_graph_ok(
        ws.path(),
        &["fuzz-ingest", "--db", db_str, trace_path.to_str().unwrap()],
    );

    let prop_args = [
        "propagate",
        "--db",
        db_str,
        "--alpha",
        "0.5",
        "--steps",
        "3",
        "--limit",
        "10",
    ];
    let prop_plain = run_graph_ok(ws.path(), &prop_args);
    assert!(!prop_plain.trim().is_empty());
    assert!(serde_json::from_str::<Value>(&prop_plain).is_err());

    let mut prop_json_args = prop_args.to_vec();
    prop_json_args.push("--json");
    let prop_json = run_graph_json(ws.path(), &prop_json_args);
    assert!(!prop_json.as_array().expect("propagate array").is_empty());

    let fuzz_args = [
        "fuzz-targets",
        "--db",
        db_str,
        "--alpha",
        "0.5",
        "--steps",
        "3",
        "--limit",
        "10",
    ];
    let fuzz_plain = run_graph_ok(ws.path(), &fuzz_args);
    assert!(!fuzz_plain.trim().is_empty());
    assert!(serde_json::from_str::<Value>(&fuzz_plain).is_err());

    let mut fuzz_json_args = fuzz_args.to_vec();
    fuzz_json_args.push("--json");
    let fuzz_json = run_graph_json(ws.path(), &fuzz_json_args);
    assert!(!fuzz_json.as_array().expect("fuzz targets array").is_empty());
}

#[test]
fn graph_snapshot_drift_and_impact_plain_and_json() {
    let (ws, db) = setup_workspace("graph_snap_drift_imp", true);
    let db_str = db.to_str().unwrap();
    run_graph_ok(ws.path(), &["index", "--db", db_str]);

    assert_eq!(
        run_graph(ws.path(), &["snapshot", "--db", db_str])
            .status
            .code(),
        Some(3)
    );
    let snap1 = run_graph_ok(ws.path(), &["snapshot", "--db", db_str, "s1"]);
    assert!(snap1.contains("s1"));

    let updated_lib =
        format!("{CLONE_FIXTURE_LIB}\npub fn delta_sum(a: i64, b: i64) -> i64 {{ a * 2 + b }}\n");
    ws.write_file("crates/demo/src/lib.rs", &updated_lib);
    run_graph_ok(ws.path(), &["index", "--db", db_str]);
    let snap2 = run_graph_ok(ws.path(), &["snapshot", "--db", db_str, "s2"]);
    assert!(snap2.contains("s2"));

    assert_eq!(
        run_graph(ws.path(), &["drift", "--db", db_str])
            .status
            .code(),
        Some(3)
    );
    assert_eq!(
        run_graph(ws.path(), &["drift", "--db", db_str, "s1"])
            .status
            .code(),
        Some(3)
    );
    assert_eq!(
        run_graph(ws.path(), &["drift", "--db", db_str, "missing", "s2"])
            .status
            .code(),
        Some(1)
    );

    let drift_plain = run_graph_ok(ws.path(), &["drift", "--db", db_str, "s1", "s2"]);
    assert!(drift_plain.contains("s1"));
    assert!(serde_json::from_str::<Value>(&drift_plain).is_err());

    let drift_json = run_graph_json(ws.path(), &["drift", "--db", db_str, "s1", "s2", "--json"]);
    assert_eq!(drift_json["from_snap"].as_str(), Some("s1"));
    assert_eq!(drift_json["to_snap"].as_str(), Some("s2"));

    assert_eq!(
        run_graph(ws.path(), &["impact", "--db", db_str])
            .status
            .code(),
        Some(3)
    );
    let impact_plain = run_graph_ok(
        ws.path(),
        &["impact", "--db", db_str, "file:crates/demo/src/lib.rs"],
    );
    assert!(impact_plain.contains("crates/demo/src/lib.rs"));
    assert!(serde_json::from_str::<Value>(&impact_plain).is_err());

    let impact_json = run_graph_json(
        ws.path(),
        &[
            "impact",
            "--db",
            db_str,
            "file:crates/demo/src/lib.rs",
            "--json",
        ],
    );
    assert_eq!(
        impact_json["target"].as_str(),
        Some("file:crates/demo/src/lib.rs")
    );
}

#[test]
fn graph_broken_schema_returns_fail_exit_codes() {
    let (ws, db) = setup_workspace("graph_broken_schema", true);
    let db_str = db.to_str().unwrap();
    {
        let store = prpl_query::SqliteHyperGraph::open(&db).expect("open db");
        store
            .conn()
            .execute_batch("DROP TABLE nodes; CREATE TABLE nodes (broken INTEGER);")
            .expect("corrupt schema");
    }
    ws.write_file(
        "trace.json",
        r#"[{"target":"fn:a","status":"crash","branch":"b","hits":1}]"#,
    );
    let trace_path = ws.path().join("trace.json");
    let trace_str = trace_path.to_str().unwrap();

    let cases: &[&[&str]] = &[
        &["index", "--db", db_str],
        &["gates", "--db", db_str],
        &["affected", "--db", db_str, "file:crates/demo/src/lib.rs"],
        &["closure", "--db", db_str, "crate:demo"],
        &["cache-record", "--db", db_str, "g", "d", "ok"],
        &["gc", "--db", db_str],
        &["status", "--db", db_str],
        &["clones", "--db", db_str, "--kind", "type2"],
        &["clones", "--db", db_str, "--kind", "type3"],
        &["supply-chain", "--db", db_str],
        &["triage", "--db", db_str],
        &["propagate", "--db", db_str],
        &["fuzz-targets", "--db", db_str],
        &["fuzz-ingest", "--db", db_str, trace_str],
        &["snapshot", "--db", db_str, "s1"],
        &["impact", "--db", db_str, "crate:demo"],
    ];
    for args in cases {
        let out = run_graph(ws.path(), args);
        assert_eq!(
            out.status.code(),
            Some(i32::from(prpl_constants::EXIT_INTERNAL)),
            "expected EXIT_INTERNAL for {args:?}, stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!out.stderr.is_empty(), "expected stderr for {args:?}");
    }
}
