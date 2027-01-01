//! Fast, focused CLI tests killing survived mutants across `prpl-cli`
//! (`build_guard`, `test_runner`, `graph_cache`, `commands_test_doc`,
//! `commands_spell`, `commands_graph`, `commands_build_shared`, `source_directory`).

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

fn prpl(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_prpl"))
        .current_dir(cwd)
        .args(args)
        .env_remove(prpl_constants::env::NO_CACHE)
        .output()
        .expect("spawn prpl")
}

fn prpl_json(cwd: &Path, args: &[&str]) -> (i32, Value) {
    let out = prpl(cwd, args);
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid JSON for {:?} (code {code}): {e}\nstdout:\n{stdout}\nstderr:\n{}",
            args,
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, parsed)
}

#[test]
fn build_guard_rejects_incompatible_and_allows_compatible_combos() {
    let dir = TempDir::new().expect("tempdir");
    let src = dir.path().join("app.prpl");
    fs::write(&src, "fn main() {\n    print(1)\n}\n").expect("write");
    let s = src.to_str().expect("utf8");

    let bad: &[&[&str]] = &[
        &[
            "build",
            "--profile",
            "embedded",
            "--target",
            "wasm32-wasip2",
            s,
        ],
        &["build", "--mcu", "rp2040", "--target", "linux-x86_64", s],
        &["build", "--profile", "embedded", "--backend", "llvm", s],
        &["build", "--target", "linux-x86_64", "--backend", "llvm", s],
        &["build", "--target", "wasm32-wasip1", "--backend", "c11", s],
        &["build", "--target", "wasm32-wasip2", "--backend", "c11", s],
        &[
            "build",
            "--target",
            "wasm32-wasip2",
            "--backend",
            "wasm-lite",
            s,
        ],
    ];
    for args in bad {
        let out = prpl(dir.path(), args);
        assert_eq!(out.status.code(), Some(3), "expected exit 3 for {args:?}");
    }

    let ok_guards: &[&[&str]] = &[
        &[
            "build",
            "--target",
            "linux-x86_64",
            "--backend",
            "c11",
            "missing.prpl",
        ],
        &[
            "build",
            "--target",
            "wasm32-wasip1",
            "--backend",
            "wasm-lite",
            "missing.prpl",
        ],
        &[
            "build",
            "--target",
            "wasm32-wasip2",
            "--backend",
            "llvm",
            "missing.prpl",
        ],
        &[
            "build",
            "--profile",
            "embedded",
            "--backend",
            "c11",
            "missing.prpl",
        ],
    ];
    for args in ok_guards {
        let out = prpl(dir.path(), args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(3));
        assert!(
            stderr.contains("missing.prpl"),
            "guard rejected compatible combo {args:?}: {stderr}"
        );
    }
}

#[test]
fn test_runner_json_reports_tested_failed_unknown_and_diagnostics() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(
        dir.path().join("pass.prpl"),
        "test `ok` {\n    assert(1 == 1)\n}\n",
    )
    .expect("w");
    fs::write(
        dir.path().join("fail.prpl"),
        "test `boom` {\n    assert(1 == 2)\n}\n",
    )
    .expect("w");
    fs::write(
        dir.path().join("empty.prpl"),
        "fn helper(): int {\n    return 1\n}\n",
    )
    .expect("w");
    fs::write(
        dir.path().join("bad.prpl"),
        "fn broken(): int {\n    return `nope`\n}\n",
    )
    .expect("w");

    let (code, v) = prpl_json(dir.path(), &["test", "--vm", "--json", "pass.prpl"]);
    assert_eq!((code, v["evidence"].as_str()), (0, Some("TESTED")));

    let (code, v) = prpl_json(dir.path(), &["test", "--vm", "--json", "fail.prpl"]);
    assert_eq!((code, v["evidence"].as_str()), (1, Some("FAILED")));

    let (code, v) = prpl_json(dir.path(), &["test", "--vm", "--json", "empty.prpl"]);
    assert_eq!((code, v["evidence"].as_str()), (1, Some("UNKNOWN")));

    let (code, v) = prpl_json(
        dir.path(),
        &["test", "--vm", "--json", "--filter", "nomatch", "pass.prpl"],
    );
    assert_eq!((code, v["evidence"].as_str()), (1, Some("FAILED")));

    let out = prpl(dir.path(), &["test", "--vm", "--json", "bad.prpl"]);
    assert_eq!(out.status.code(), Some(3));
}

#[test]
fn prove_empty_plain_and_json() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(
        dir.path().join("empty.prpl"),
        "fn f(x: int): int {\n    return x + 1\n}\n",
    )
    .expect("w");

    let empty_plain = prpl(dir.path(), &["prove", "empty.prpl"]);
    assert_eq!(empty_plain.status.code(), Some(1));
    assert!(empty_plain.stdout.is_empty());
    assert!(!empty_plain.stderr.is_empty());

    let (c, v) = prpl_json(dir.path(), &["prove", "--json", "empty.prpl"]);
    assert_eq!(
        (c, v["evidence"].as_str(), v["total"].as_u64()),
        (1, Some("UNKNOWN"), Some(0))
    );
}

#[test]
fn prove_ok_and_failed_plain_and_json() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(
        dir.path().join("ok.prpl"),
        "prove `inc` {\n    let x: int = any()\n    assume(x >= 0 && x < 1000)\n    assert(x + 1 > x)\n}\n",
    )
    .expect("w");
    fs::write(
        dir.path().join("mixed_fail.prpl"),
        "prove `inc` {\n    let x: int = any()\n    assume(x >= 0 && x < 1000)\n    assert(x + 1 > x)\n}\nprove `bad` {\n    let y: int = any()\n    assume(y >= 0 && y < 1000)\n    assert(y + 1 < 0)\n}\n",
    )
    .expect("w");

    let out = prpl(dir.path(), &["prove", "ok.prpl"]);
    assert_eq!(out.status.code(), Some(0));
    let ok_stdout = String::from_utf8_lossy(&out.stdout);
    assert!(ok_stdout.contains("PROVED inc"));
    assert!(ok_stdout.contains("1 proved, 0 not proved"));
    let (c, v) = prpl_json(dir.path(), &["prove", "--json", "ok.prpl"]);
    assert_eq!(
        (c, v["evidence"].as_str(), v["proved"].as_u64()),
        (0, Some("PROVED"), Some(1))
    );

    let out = prpl(dir.path(), &["prove", "mixed_fail.prpl"]);
    assert_eq!(out.status.code(), Some(1));
    let mf_stdout = String::from_utf8_lossy(&out.stdout);
    let mf_stderr = String::from_utf8_lossy(&out.stderr);
    assert!(mf_stdout.contains("1 proved, 1 not proved"));
    assert!(mf_stdout.contains("FAILED") || mf_stderr.contains("FAILED"));
    let (c, v) = prpl_json(dir.path(), &["prove", "--json", "mixed_fail.prpl"]);
    assert_eq!(
        (c, v["evidence"].as_str(), v["bounded"].as_u64()),
        (1, Some("FAILED"), Some(0))
    );
}

#[test]
fn prove_bounded_and_mixed_json() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(
        dir.path().join("mixed_bound.prpl"),
        "fn count(n: int): int {\n    let mut x = 0\n    for i in 0..n { x += 1 }\n    return x\n}\nprove `inc` {\n    let x: int = any()\n    assume(x >= 0 && x < 1000)\n    assert(x + 1 > x)\n}\nprove `bounded` {\n    let n: int(0, 10) = any()\n    assert(count(n) < 20)\n}\n",
    )
    .expect("w");
    fs::write(
        dir.path().join("bound_and_fail.prpl"),
        "fn count(n: int): int {\n    let mut x = 0\n    for i in 0..n { x += 1 }\n    return x\n}\nprove `bounded` {\n    let n: int(0, 10) = any()\n    assert(count(n) < 20)\n}\nprove `bad` {\n    let y: int = any()\n    assume(y >= 0 && y < 1000)\n    assert(y + 1 < 0)\n}\n",
    )
    .expect("w");

    let (c, v) = prpl_json(dir.path(), &["prove", "--json", "mixed_bound.prpl"]);
    assert_eq!(
        (c, v["evidence"].as_str(), v["bounded"].as_u64()),
        (1, Some("FAILED"), Some(1))
    );
    let (c, v) = prpl_json(
        dir.path(),
        &["prove", "--json", "--accept-bounded", "mixed_bound.prpl"],
    );
    assert_eq!(
        (c, v["evidence"].as_str(), v["bounded"].as_u64()),
        (0, Some("BOUNDED"), Some(1))
    );
    let (c, v) = prpl_json(
        dir.path(),
        &["prove", "--json", "--accept-bounded", "bound_and_fail.prpl"],
    );
    assert_eq!((c, v["evidence"].as_str()), (1, Some("FAILED")));
}

#[test]
fn spell_loads_package_dictionary_handles_no_manifest_and_bad_manifest() {
    let dir = TempDir::new().expect("tempdir");
    let spell_manifest = format!(
        "{}\n[spell]\ndictionary_file = \"words.txt\"\n",
        prpl_test_support::ManifestBuilder::new("demo", "0.1.0").build_toml()
    );
    fs::write(dir.path().join("pkg.toml"), spell_manifest).expect("pkg");
    fs::write(dir.path().join("words.txt"), "recieve\n").expect("dict");
    fs::write(
        dir.path().join("a.prpl"),
        "// recieve\nfn ok(): int {\n    return 1\n}\n",
    )
    .expect("a");
    fs::write(
        dir.path().join("b.prpl"),
        "// recieve\nfn two(): int {\n    return 2\n}\n",
    )
    .expect("b");

    let out = prpl(dir.path(), &["spell", "."]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let plain = TempDir::new().expect("tempdir");
    fs::write(
        plain.path().join("ok.prpl"),
        "fn ok(): int {\n    return 1\n}\n",
    )
    .expect("ok");
    assert_eq!(
        prpl(plain.path(), &["spell", "ok.prpl"]).status.code(),
        Some(0)
    );

    let bad = TempDir::new().expect("tempdir");
    fs::write(bad.path().join("pkg.toml"), "not = [valid toml\n").expect("bad");
    fs::write(
        bad.path().join("a.prpl"),
        "fn ok(): int {\n    return 1\n}\n",
    )
    .expect("a");
    let bad_out = prpl(bad.path(), &["spell", "a.prpl"]);
    assert_eq!(bad_out.status.code(), Some(3));
    assert!(!bad_out.stderr.is_empty());
}

#[test]
fn graph_cli_validates_flags_and_bounds() {
    let dir = TempDir::new().expect("tempdir");
    let bad_cases: &[&[&str]] = &[
        &["graph", "clones", "--min-sim", "notanumber"],
        &["graph", "clones", "--min-sim", "2.0"],
        &["graph", "clones", "--min-sim", "NaN"],
        &["graph", "propagate", "--alpha", "bad"],
        &["graph", "clones", "--kind", "--json"],
        &["graph", "clones", "--kind"],
        &["graph", "clones", "--unknown-flag"],
    ];
    for args in bad_cases {
        assert_eq!(
            prpl(dir.path(), args).status.code(),
            Some(3),
            "args={args:?}"
        );
    }
    let db = dir.path().join("g.sqlite");
    let db_s = db.to_str().expect("utf8");
    assert_eq!(
        prpl(dir.path(), &["graph", "index", "--db", db_s])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        prpl(
            dir.path(),
            &["graph", "clones", "--db", db_s, "--min-sim", "1.0"]
        )
        .status
        .code(),
        Some(0)
    );
}

#[test]
fn graph_cli_gates_evidence_and_snapshot_json() {
    let dir = TempDir::new().expect("tempdir");
    fs::create_dir_all(dir.path().join("crates/demo/src")).expect("mkdir");
    fs::create_dir_all(dir.path().join("tooling/standards")).expect("mkdir");
    fs::create_dir_all(dir.path().join("formal")).expect("mkdir");
    fs::create_dir_all(dir.path().join("security")).expect("mkdir");
    fs::write(
        dir.path().join("Cargo.toml"),
        format!(
            "{}\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
            prpl_test_support::minimal_workspace_manifest(&["crates/demo"])
        ),
    )
    .expect("Cargo.toml");
    fs::write(
        dir.path().join("crates/demo/Cargo.toml"),
        format!(
            "{}\n[lints]\nworkspace = true\n",
            prpl_test_support::minimal_manifest("demo", "0.1.0")
        ),
    )
    .expect("demo Cargo.toml");
    fs::write(
        dir.path().join("crates/demo/src/lib.rs"),
        "#![forbid(unsafe_code)]\npub fn f(x: i64) -> i64 { x + 1 }\n",
    )
    .expect("lib.rs");
    fs::write(
        dir.path().join("tooling/standards/ownership.toml"),
        "[complexity]\nvendor = []\n",
    )
    .expect("ownership");
    fs::write(
        dir.path().join("tooling/standards/parity_matrix.toml"),
        "[parity]\nrequire_recorded_runs = false\nbackends = []\n",
    )
    .expect("parity_matrix");
    fs::write(dir.path().join("formal/p.smt2"), "(check-sat)\n").expect("formal");
    fs::write(dir.path().join("security/stride.toml"), "[S]\nt = \"ok\"\n").expect("stride");
    let db = dir.path().join("g.sqlite");
    let db_s = db.to_str().expect("utf8");

    assert_eq!(
        prpl(dir.path(), &["graph", "index", "--db", db_s])
            .status
            .code(),
        Some(0)
    );
    let (c, sj) = prpl_json(
        dir.path(),
        &["graph", "snapshot", "--db", db_s, "--json", "s1"],
    );
    assert_eq!((c, sj["snap_id"].as_str()), (0, Some("s1")));

    let (gc, gj) = prpl_json(dir.path(), &["graph", "gates", "--db", db_s, "--json"]);
    assert_eq!((gc, gj["evidence"].as_str()), (0, Some("TESTED")));
    let gp = prpl(dir.path(), &["graph", "gates", "--db", db_s]);
    assert_eq!(gp.status.code(), Some(0));
    assert!(
        !String::from_utf8_lossy(&gp.stdout)
            .trim_start()
            .starts_with('{')
    );

    fs::remove_file(dir.path().join("security/stride.toml")).expect("rm");
    assert_eq!(
        prpl(dir.path(), &["graph", "index", "--db", db_s])
            .status
            .code(),
        Some(0)
    );
    let (fc, fj) = prpl_json(dir.path(), &["graph", "gates", "--db", db_s, "--json"]);
    assert_eq!((fc, fj["evidence"].as_str()), (1, Some("FAILED")));
    let fp = prpl(dir.path(), &["graph", "gates", "--db", db_s]);
    assert_eq!(fp.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&fp.stderr).contains("stride_inventory"));
}

#[test]
fn graph_cache_missing_and_disabled() {
    let dir = TempDir::new().expect("tempdir");
    let sub = dir.path().join("suite");
    fs::create_dir_all(&sub).expect("mkdir");
    fs::write(
        sub.join("pkg.toml"),
        prpl_test_support::ManifestBuilder::new("s", "0.1.0").build_toml(),
    )
    .expect("pkg");
    fs::write(sub.join("t.prpl"), "test `one` {\n    assert(1 == 1)\n}\n").expect("t");

    assert_eq!(
        prpl(dir.path(), &["test", "--vm", "--cached", "missing.prpl"])
            .status
            .code(),
        Some(3)
    );
    assert_eq!(
        prpl(dir.path(), &["test", "--vm", "suite/t.prpl"])
            .status
            .code(),
        Some(0)
    );
    assert!(!sub.join(".prpl/hypergraph.sqlite").exists());
}

#[test]
fn graph_cache_tracks_toggles_values_rel_paths_and_bypass() {
    let dir = TempDir::new().expect("tempdir");
    let sub = dir.path().join("suite");
    fs::create_dir_all(&sub).expect("mkdir");
    fs::write(
        sub.join("pkg.toml"),
        prpl_test_support::ManifestBuilder::new("s", "0.1.0").build_toml(),
    )
    .expect("pkg");
    fs::write(
        sub.join("t_test.prpl"),
        "test `one` {\n    assert(1 == 1)\n}\n",
    )
    .expect("t");

    let (c1, _) = prpl_json(&sub, &["test", "--vm", "--cached", "--json", "."]);
    assert_eq!(c1, 0);
    let (c2, hit_dot) = prpl_json(&sub, &["test", "--vm", "--cached", "--json", "."]);
    assert_eq!((c2, hit_dot["cached"].as_bool()), (0, Some(true)));
    assert_eq!(hit_dot["gate"].as_str(), Some("prpl_test:.:vm:both:L1"));

    let (c3, upd) = prpl_json(
        &sub,
        &["test", "--vm", "--cached", "--update", "--json", "."],
    );
    assert_eq!(c3, 0);
    assert!(upd.get("cached").is_none());

    let (_, miss_ci) = prpl_json(&sub, &["test", "--vm", "--cached", "--ci", "--json", "."]);
    assert!(miss_ci.get("cached").is_none());

    let (_, miss_seed) = prpl_json(
        &sub,
        &["test", "--vm", "--cached", "--seed", "7", "--json", "."],
    );
    assert!(miss_seed.get("cached").is_none());
}

#[test]
fn graph_cache_tracks_manifest_sibling_prpl_and_ignores_non_prpl() {
    let dir = TempDir::new().expect("tempdir");
    let sub = dir.path().join("pkg");
    fs::create_dir_all(sub.join("nested")).expect("mkdir");
    fs::write(
        sub.join("pkg.toml"),
        prpl_test_support::ManifestBuilder::new("p", "0.1.0").build_toml(),
    )
    .expect("pkg");
    fs::write(
        sub.join("main_test.prpl"),
        "test `a` {\n    assert(1 == 1)\n}\n",
    )
    .expect("m");
    fs::write(sub.join("helper.prpl"), "fn h(): int {\n    return 1\n}\n").expect("h");
    fs::write(sub.join("notes.txt"), "v1").expect("n");

    let (_, _) = prpl_json(
        &sub,
        &["test", "--vm", "--cached", "--json", "main_test.prpl"],
    );
    fs::write(sub.join("notes.txt"), "v2").expect("n2");
    let (_, hit_after_txt) = prpl_json(
        &sub,
        &["test", "--vm", "--cached", "--json", "main_test.prpl"],
    );
    assert_eq!(hit_after_txt["cached"], true);

    fs::write(sub.join("helper.prpl"), "fn h(): int {\n    return 2\n}\n").expect("h2");
    let (_, miss_after_helper) = prpl_json(
        &sub,
        &["test", "--vm", "--cached", "--json", "main_test.prpl"],
    );
    assert!(miss_after_helper.get("cached").is_none());

    fs::write(
        sub.join("pkg.toml"),
        prpl_test_support::ManifestBuilder::new("p", "0.2.0").build_toml(),
    )
    .expect("p2");
    let (_, miss_after_pkg) = prpl_json(
        &sub,
        &["test", "--vm", "--cached", "--json", "main_test.prpl"],
    );
    assert!(miss_after_pkg.get("cached").is_none());
}

#[test]
fn graph_cache_plain_hit_no_manifest_and_fail_never_cached() {
    let plain = TempDir::new().expect("plain");
    fs::write(
        plain.path().join("a.prpl"),
        "test `a` {\n    assert(1 == 1)\n}\n",
    )
    .expect("a");
    fs::write(
        plain.path().join("b.prpl"),
        "fn b(): int {\n    return 1\n}\n",
    )
    .expect("b");
    let (_, _) = prpl_json(
        plain.path(),
        &["test", "--vm", "--cached", "--json", "a.prpl"],
    );
    fs::write(
        plain.path().join("b.prpl"),
        "fn b(): int {\n    return 2\n}\n",
    )
    .expect("b2");

    let plain_hit = prpl(plain.path(), &["test", "--vm", "--cached", "a.prpl"]);
    assert_eq!(plain_hit.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&plain_hit.stdout).contains("PASS (cached in hypergraph"));

    let (_, no_cache_flag) = prpl_json(
        plain.path(),
        &["test", "--vm", "--cached", "--no-cache", "--json", "a.prpl"],
    );
    assert!(no_cache_flag.get("cached").is_none());

    let env_out = Command::new(env!("CARGO_BIN_EXE_prpl"))
        .current_dir(plain.path())
        .args(["test", "--vm", "--cached", "--json", "a.prpl"])
        .env(prpl_constants::env::NO_CACHE, "1")
        .output()
        .expect("spawn prpl");
    let env_json: Value = serde_json::from_slice(&env_out.stdout).expect("env json");
    assert!(env_json.get("cached").is_none());

    fs::write(
        plain.path().join("a.prpl"),
        "test `a` {\n    assert(1 == 2)\n}\n",
    )
    .expect("fail");
    assert_eq!(
        prpl(plain.path(), &["test", "--vm", "--cached", "a.prpl"])
            .status
            .code(),
        Some(1)
    );
    assert_eq!(
        prpl(plain.path(), &["test", "--vm", "--cached", "a.prpl"])
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn emit_pco_flag_forms_create_parent_and_write() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(
        dir.path().join("app.prpl"),
        "fn main() {\n    print(1)\n}\n",
    )
    .expect("app");
    let pco1 = dir.path().join("nested/sub/p1.json");
    let pco2 = dir.path().join("p2.json");

    let out1 = prpl(
        dir.path(),
        &[
            "build",
            "--target",
            "wasm32-wasip1",
            "--backend",
            "wasm-lite",
            &format!("--emit-pco={}", pco1.display()),
            "app.prpl",
            "-o",
            "a1.wasm",
        ],
    );
    assert_eq!(
        out1.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out1.stderr)
    );
    assert!(pco1.is_file());

    let out2 = prpl(
        dir.path(),
        &[
            "build",
            "--target",
            "wasm32-wasip1",
            "--backend",
            "wasm-lite",
            "--emit-pco",
            "p2.json",
            "app.prpl",
            "-o",
            "a2.wasm",
        ],
    );
    assert_eq!(
        out2.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out2.stderr)
    );
    assert!(pco2.is_file());
}

#[test]
fn check_generated_profile_directory() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(
        dir.path().join("app.prpl"),
        "fn main() {\n    print(1)\n}\n",
    )
    .expect("app");
    let chk = prpl(dir.path(), &["check", "--profile", "generated", "."]);
    assert_eq!(
        chk.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&chk.stderr)
    );
}
