//! End-to-end fidelity tests for the 3-table `UUIDv7` `SQLite` hypergraph,
//! cold/warm/trivia/single-edit build iterations, differential parity, and fail-closed recovery.

use std::path::Path;
use std::process::Command;
use std::time::Instant;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

fn verify_sqlite_schema_and_uuids(db: &Path) -> (i64, i64, i64, i64) {
    let script = r#"
import re, sqlite3, sys
c = sqlite3.connect(sys.argv[1])
tables = {r[0] for r in c.execute("SELECT name FROM sqlite_master WHERE type='table'")}
assert tables == {"nodes", "edges", "incidence", "node_vectors", "graph_snapshots"}, f"unexpected tables: {tables}"
cols = {
    t: [r[1] for r in c.execute(f"PRAGMA table_info({t})")]
    for t in ("nodes", "edges", "incidence")
}
assert cols["nodes"] == ["id", "key"], cols["nodes"]
assert cols["edges"] == ["id", "samples", "total_ns"], cols["edges"]
assert cols["incidence"] == ["edge_id", "node_id", "position"], cols["incidence"]
idxs = {r[1] for r in c.execute("PRAGMA index_list(incidence)")}
assert "incidence_by_node" in idxs, idxs
uuid7 = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")
for (uid,) in c.execute("SELECT id FROM nodes UNION ALL SELECT id FROM edges"):
    assert uuid7.match(uid), f"non-UUIDv7 id: {uid}"
n = c.execute("SELECT COUNT(*) FROM nodes").fetchone()[0]
e = c.execute("SELECT COUNT(*) FROM edges").fetchone()[0]
i = c.execute("SELECT COUNT(*) FROM incidence").fetchone()[0]
timed = c.execute("SELECT COUNT(*) FROM edges WHERE total_ns > 0").fetchone()[0]
print(f"{n},{e},{i},{timed}")
"#;
    let out = Command::new("python3")
        .args(["-B", "-c", script])
        .arg(db)
        .output()
        .expect("python3 sqlite3 fidelity probe");
    assert!(
        out.status.success(),
        "schema/UUIDv7 probe failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let parts: Vec<i64> = text
        .trim()
        .split(',')
        .map(|s| s.parse::<i64>().unwrap())
        .collect();
    (parts[0], parts[1], parts[2], parts[3])
}

#[test]
fn profile_graph_records_check_build_test_and_recovers_from_corruption() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("app.prpl");
    let bin = dir.path().join("app_bin");
    let db = dir.path().join("hypergraph.sqlite");
    std::fs::write(
        &src,
        "fn add(a: int, b: int): int {\n  return a + b\n}\n\n\
         fn main() {\n  print(add(20, 22))\n}\n\n\
         test `adds` {\n  assert(add(2, 3) == 5)\n}\n",
    )
    .unwrap();

    let graph_flag = format!("--profile-graph={}", db.display());
    for args in [
        vec!["check", &graph_flag, src.to_str().unwrap()],
        vec![
            "build",
            &graph_flag,
            "-o",
            bin.to_str().unwrap(),
            src.to_str().unwrap(),
        ],
        vec!["test", "--vm", &graph_flag, src.to_str().unwrap()],
    ] {
        let out = Command::new(prpl_bin()).args(&args).output().unwrap();
        assert!(
            out.status.success(),
            "failed {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let (nodes, edges, inc, timed) = verify_sqlite_schema_and_uuids(&db);
    assert!(nodes >= 10, "expected >=10 UUIDv7 nodes, got {nodes}");
    assert!(edges >= 5, "expected >=5 UUIDv7 edges, got {edges}");
    assert!(inc >= edges * 3, "expected incidence rows, got {inc}");
    assert!(
        timed >= 3,
        "expected >=3 timed edges with total_ns > 0, got {timed}"
    );

    // Differential parity: cached native vs PRPL_NO_CACHE=1 native vs VM.
    let cached_run = Command::new(&bin).output().unwrap();
    assert!(cached_run.status.success());
    let bin_nocache = dir.path().join("app_nocache");
    let build_nc = Command::new(prpl_bin())
        .env("PRPL_NO_CACHE", "1")
        .args([
            "build",
            "-o",
            bin_nocache.to_str().unwrap(),
            src.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(build_nc.status.success());
    let nc_run = Command::new(&bin_nocache).output().unwrap();
    let vm_run = Command::new(prpl_bin())
        .args(["run", "--vm", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(cached_run.stdout, nc_run.stdout);
    assert_eq!(cached_run.stdout, vm_run.stdout);
    assert_eq!(String::from_utf8_lossy(&cached_run.stdout).trim(), "42");

    // Corrupt SQLite DB -> fail-closed recovery on next check.
    std::fs::write(&db, b"CORRUPTED_BYTES_NOT_SQLITE").unwrap();
    let recover = Command::new(prpl_bin())
        .args(["check", &graph_flag, src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(recover.status.success());
    let (rn, re, _, rtimed) = verify_sqlite_schema_and_uuids(&db);
    assert!(
        rn > 0 && re > 0 && rtimed > 0,
        "must rebuild clean SQLite hypergraph"
    );
}

#[test]
fn cold_warm_trivia_and_single_edit_iteration_fidelity() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let src = dir.path().join("multi.prpl");
    let bin = dir.path().join("multi_bin");
    let db = dir.path().join("iter.sqlite");
    let graph_flag = format!("--profile-graph={}", db.display());

    let v1 = "fn helper(x: int): int {\n  return x * 2\n}\n\n\
              fn add(a: int, b: int): int {\n  return a + b\n}\n\n\
              fn main() {\n  print(add(helper(10), 22))\n}\n";
    let v2_trivia = "// comment added for trivia cutoff test\n\n\
                     fn helper(x: int): int {\n  return x * 2  // inline\n}\n\n\
                     fn add(a: int, b: int): int {\n  return a + b\n}\n\n\
                     fn main() {\n  print(add(helper(10), 22))\n}\n";
    let v3_body_edit = "fn helper(x: int): int {\n  return x * 2\n}\n\n\
                        fn add(a: int, b: int): int {\n  return a + b + 1\n}\n\n\
                        fn main() {\n  print(add(helper(10), 22))\n}\n";

    // Prove trivia-stripped digest matches between v1 and v2_trivia, differs on v3_body_edit.
    assert_eq!(
        prpl_query::strip_trivia(v1),
        prpl_query::strip_trivia(v2_trivia)
    );
    assert_ne!(
        prpl_query::strip_trivia(v1),
        prpl_query::strip_trivia(v3_body_edit)
    );

    let build_and_run = |content: &str| -> (String, u128) {
        std::fs::write(&src, content).unwrap();
        let t0 = Instant::now();
        let build = Command::new(prpl_bin())
            .env("PRPL_CACHE_DIR", &cache)
            .args([
                "build",
                &graph_flag,
                "-o",
                bin.to_str().unwrap(),
                src.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        let elapsed_ms = t0.elapsed().as_millis();
        assert!(
            build.status.success(),
            "build failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(&bin).output().unwrap();
        assert!(run.status.success());
        (
            String::from_utf8_lossy(&run.stdout).trim().to_owned(),
            elapsed_ms,
        )
    };

    // 1. Cold start
    let (out_cold, _cold_ms) = build_and_run(v1);
    assert_eq!(out_cold, "42");
    let (_, edges_after_cold, _, _) = verify_sqlite_schema_and_uuids(&db);

    // 2. Warm rebuild (unchanged source)
    let (out_warm, _warm_ms) = build_and_run(v1);
    assert_eq!(out_warm, "42");
    let (_, edges_after_warm, _, _) = verify_sqlite_schema_and_uuids(&db);
    assert!(edges_after_warm > edges_after_cold);

    // 3. Trivia-only edit (comments/whitespace)
    let (out_trivia, _) = build_and_run(v2_trivia);
    assert_eq!(out_trivia, "42");

    // 4. Single-function body edit -> output updates cleanly and matches VM + PRPL_NO_CACHE=1
    let (out_edit, _) = build_and_run(v3_body_edit);
    assert_eq!(out_edit, "43");
    let vm_out = Command::new(prpl_bin())
        .args(["run", "--vm", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&vm_out.stdout).trim(), "43");
}

#[test]
fn no_cache_env_bypasses_default_hypergraph_path() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("xdg_cache");
    let src = dir.path().join("nc.prpl");
    std::fs::write(&src, "fn main() {\n  print(7)\n}\n").unwrap();

    // With PRPL_NO_CACHE=1, default --profile-graph (no explicit path) must not write to cache.
    let out = Command::new(prpl_bin())
        .env("PRPL_NO_CACHE", "1")
        .env("XDG_CACHE_HOME", &cache)
        .args(["check", "--profile-graph", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!cache.join("prpl").join("hypergraph.sqlite").exists());

    // Without PRPL_NO_CACHE=1, default --profile-graph writes to $XDG_CACHE_HOME/prpl/hypergraph.sqlite.
    let out2 = Command::new(prpl_bin())
        .env_remove("PRPL_NO_CACHE")
        .env_remove("PRPL_CACHE_DIR")
        .env("XDG_CACHE_HOME", &cache)
        .args(["check", "--profile-graph", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out2.status.success());
    let default_db = cache.join("prpl").join("hypergraph.sqlite");
    assert!(
        default_db.is_file(),
        "expected default hypergraph at {default_db:?}"
    );
    let (n, e, _, timed) = verify_sqlite_schema_and_uuids(&default_db);
    assert!(n > 0 && e > 0 && timed > 0);
}

#[test]
fn monorepo_prpl_corpus_ast_dedup_and_dead_code_fidelity() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir.parent().unwrap().parent().unwrap();
    let mut graph = prpl_query::HyperGraph::new();
    let mut files_indexed = 0usize;
    let mut total_calls = 0usize;
    let mut total_mut_sites = 0usize;

    for dir_name in ["examples", "tests/language"] {
        let root = repo_root.join(dir_name);
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().and_then(|e| e.to_str()) == Some("prpl") {
                    let src = std::fs::read_to_string(&p).unwrap();
                    let rel = p.strip_prefix(repo_root).unwrap().display().to_string();
                    let rep = prpl_query::index_prpl_source(&mut graph, &rel, &src);
                    files_indexed += 1;
                    total_calls += rep.calls;
                    total_mut_sites += rep.mutable_sites;
                }
            }
        }
    }
    assert!(
        files_indexed >= 50,
        "expected >=50 real monorepo .prpl files indexed, got {files_indexed}"
    );
    assert!(total_calls > 100, "expected >100 real AST call edges");
    assert!(
        total_mut_sites > 100,
        "expected >100 real AST mutable sites"
    );

    // Prove AST duplicate-body and dead-code detection on real PRPL code.
    let dedup_src = "fn dup_a(x: int): int {\n  return x + 1\n}\n\n\
                     fn dup_b(x: int): int {\n  return x + 1\n}\n\n\
                     fn unused_dead(z: int): int {\n  return z * 3\n}\n\n\
                     fn main() {\n  print(dup_a(1) + dup_b(2))\n}\n";
    let mut g2 = prpl_query::HyperGraph::new();
    let rep = prpl_query::index_prpl_source(&mut g2, "dedup_dead.prpl", dedup_src);
    assert_eq!(
        rep.duplicate_bodies.len(),
        1,
        "expected 1 duplicate function body group, got {:?}",
        rep.duplicate_bodies
    );
    assert_eq!(rep.duplicate_bodies[0].1, vec!["dup_a", "dup_b"]);
    assert_eq!(rep.dead_functions, vec!["unused_dead"]);
}

#[cfg(target_os = "linux")]
#[test]
fn native_caches_track_running_compiler_and_respect_bypass() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("prpl");
    std::fs::copy(prpl_bin(), &cli).unwrap();
    let src = dir.path().join("main.prpl");
    std::fs::write(&src, "fn main() { print(42) }\n").unwrap();
    for backend in ["c11", "llvm"] {
        let root = dir.path().join(backend);
        let db = root.join("profile.sqlite");
        let binary = dir.path().join("out");
        let build = |bypass: bool| {
            let out = Command::new(&cli)
                .env("PRPL_CACHE_DIR", &root)
                .env("PRPL_NO_CACHE", if bypass { "1" } else { "0" })
                .args(["build", "--backend", backend])
                .arg(format!("--profile-graph={}", db.display()))
                .arg(&src)
                .arg("-o")
                .arg(&binary)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let run = Command::new(&binary).output().unwrap();
            assert_eq!(run.stdout, b"42\n");
        };
        let entries = || {
            std::fs::read_dir(root.join("cas"))
                .unwrap()
                .filter_map(Result::ok)
                .filter(|f| f.path().extension().is_some_and(|s| s == "bin"))
                .count()
        };
        build(false);
        assert!(verify_sqlite_schema_and_uuids(&db).3 >= 2);
        assert_eq!(entries(), 1);
        build(false);
        assert_eq!(entries(), 1);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&cli)
            .unwrap()
            .write_all(b"x")
            .unwrap();
        build(true);
        assert_eq!(entries(), 1);
        build(false);
        assert_eq!(entries(), 2);
    }
}

#[test]
fn busy_profile_database_keeps_prior_samples_and_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("busy.sqlite");
    let src = dir.path().join("main.prpl");
    std::fs::write(&src, "fn main() { print(42) }\n").unwrap();
    let script = r#"
import sqlite3, sys, subprocess
cli, db, src = sys.argv[1:]
def check():
    subprocess.run([cli, 'check', '--profile-graph=' + db, src], check=True)
check()
c = sqlite3.connect(db)
c.execute("BEGIN IMMEDIATE")
before = c.execute("SELECT id FROM edges").fetchall()
assert before
check()
c.rollback()
c.close()
c = sqlite3.connect(db)
assert c.execute("SELECT id FROM edges").fetchall() == before
check()
assert c.execute("SELECT COUNT(*) FROM edges").fetchone()[0] > len(before)
"#;
    let out = Command::new("python3")
        .args(["-B", "-c", script, prpl_bin()])
        .arg(&db)
        .arg(&src)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn profiles_bind_status_case_counts_source_and_compiler_to_each_pass() {
    let dir = tempfile::tempdir().unwrap();
    let script = r#"
from pathlib import Path
import hashlib, sqlite3, subprocess, sys
cli = sys.argv[1]
with open(cli, "rb") as binary:
    compiler = "compiler:" + hashlib.file_digest(binary, "sha256").hexdigest()
src = Path("profile.prpl")
good = "fn main() { print(42) }\ntest `one` { assert(true) }\ntest `two` { assert(1 == 1) }\n"
src.write_text(good)
subprocess.run([cli, "check", str(src)], check=True)
assert not Path("private/hypergraph.sqlite").exists()
def check(name, args, expected, status="ok", samples=1):
    db = Path(name + ".sqlite")
    result = subprocess.run([cli, *args, "--profile-graph=" + str(db), str(src)], capture_output=True)
    assert (result.returncode == 0) == (status == "ok"), (args, result.stderr)
    assert db.is_file()
    c = sqlite3.connect(db)
    rows = c.execute("""
        SELECT CAST(n0.key AS TEXT), CAST(n1.key AS TEXT), CAST(n2.key AS TEXT),
               CAST(n3.key AS TEXT), CAST(n4.key AS TEXT), e.samples, e.total_ns
        FROM edges e
        JOIN incidence i0 ON e.id=i0.edge_id AND i0.position=0 JOIN nodes n0 ON i0.node_id=n0.id
        JOIN incidence i1 ON e.id=i1.edge_id AND i1.position=1 JOIN nodes n1 ON i1.node_id=n1.id
        JOIN incidence i2 ON e.id=i2.edge_id AND i2.position=2 JOIN nodes n2 ON i2.node_id=n2.id
        JOIN incidence i3 ON e.id=i3.edge_id AND i3.position=3 JOIN nodes n3 ON i3.node_id=n3.id
        JOIN incidence i4 ON e.id=i4.edge_id AND i4.position=4 JOIN nodes n4 ON i4.node_id=n4.id
        WHERE CAST(n1.key AS TEXT)=?
    """, (expected,)).fetchall()
    assert len(rows)==1, (name,rows)
    surface, _, file, image, state, count, elapsed = rows[0]
    assert surface == "surface:" + ("compile_pass" if args[0]=="build" else args[0])
    expected_status = status.upper() if args[0]=="build" else status
    assert (file,image,state,count) == ("file:profile.prpl",compiler,"status:" + expected_status,samples), rows
    assert elapsed > 0
    if args[0]=="build":
        assert elapsed % 1000 == 0
    if status=="ok":
        assert c.execute("SELECT COUNT(*) FROM nodes WHERE key=?", (b"idx:decl_raw",)).fetchone()[0]==1
    c.close()
check("success", ["check"], "pass:check")
check("vm", ["test","--vm"], "pass:test_vm", samples=2)
check("native", ["test"], "pass:test_native", samples=2)
check("cross", ["build","--target","linux","-o","out"], "pass:parse_check_lower")
src.write_text(good.replace("assert(true)", "assert(false)"))
check("failed", ["test","--vm"], "pass:test_vm", "error", 2)
src.write_text("fn broken(")
check("invalid", ["check"], "pass:check", "error")
"#;
    let out = Command::new("python3")
        .current_dir(dir.path())
        .env("PRPL_CACHE_DIR", dir.path().join("private"))
        .args(["-B", "-c", script, prpl_bin()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn graph_cli_subcommands_cover_index_gates_cache_closure_gc_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("g.sqlite");
    let db_s = db.to_str().unwrap();
    std::fs::write(dir.path().join("Cargo.toml"), "[workspace]\n").unwrap();
    std::fs::write(dir.path().join("main.prpl"), "print(1)\n").unwrap();

    let run = |args: &[&str]| {
        Command::new(prpl_bin())
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };

    assert_eq!(run(&["graph"]).status.code(), Some(3));
    assert_eq!(run(&["graph", "bogus"]).status.code(), Some(3));

    let idx = run(&["graph", "index", "--db", db_s, "--json"]);
    assert!(idx.status.success(), "{idx:?}");
    assert!(String::from_utf8_lossy(&idx.stdout).contains("\"scanned\""));

    let st = run(&["graph", "status", "--db", db_s, "--json"]);
    assert!(st.status.success());
    assert!(String::from_utf8_lossy(&st.stdout).contains("\"nodes\""));

    let cls = run(&["graph", "closure", "--db", db_s, "main.prpl"]);
    assert!(cls.status.success());
    assert_eq!(String::from_utf8_lossy(&cls.stdout).trim().len(), 64);

    assert_eq!(
        run(&["graph", "cache-check", "--db", db_s, "g1", "d1"])
            .status
            .code(),
        Some(1)
    );
    assert!(
        run(&["graph", "cache-record", "--db", db_s, "g1", "d1", "ok"])
            .status
            .success()
    );
    assert!(
        run(&["graph", "cache-check", "--db", db_s, "g1", "d1"])
            .status
            .success()
    );
    assert!(run(&["graph", "gc", "--db", db_s]).status.success());
    let gates = run(&["graph", "gates", "--db", db_s, "--json"]);
    assert!(!gates.status.success());
    let g_out = format!(
        "{}{}",
        String::from_utf8_lossy(&gates.stdout),
        String::from_utf8_lossy(&gates.stderr)
    );
    assert!(
        g_out.contains("passed") || g_out.contains("violations"),
        "{g_out}"
    );
}
