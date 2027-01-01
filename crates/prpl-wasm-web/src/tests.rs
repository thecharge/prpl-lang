//! Exercise the same JSON entry points used by the browser.
use super::*;

const FILE: &str = "session.prpl";

fn response(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn run(source: &str, files: &str, args: &str, flags: u8) -> Value {
    response(&prpl_run_vm_with_flags(
        source, FILE, 3, files, args, "", flags,
    ))
}

#[test]
fn explicit_inputs_are_per_invocation() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-wasm-web/tests_explicit_inputs_are_per_invocation.prpl"
    ));
    let args = r#"{"args":["one"],"stdin":["two"],"environment":{"COLOR":"blue"}}"#;
    for flags in 0..4 {
        let reply = run(source, r#"{"input.txt":"three"}"#, args, flags);
        assert_eq!(reply["stdout"], "one two blue three\n", "{reply}");
        assert_eq!(reply["exit_code"], 0);
        assert_eq!(inputs::tree_shaking(flags), flags >= 2);
    }
    let empty = run(source, "{}", "[]", 0);
    assert_eq!(empty["exit_code"], 1);
    assert!(empty["stderr"].as_str().unwrap().contains("no input"));
    assert_eq!(inputs::Invocation::parse(r#"["one"]"#).args, ["one"]);
    assert!(inputs::Invocation::parse("invalid").args.is_empty());
}

#[test]
fn empty_filesystem_has_no_host_fallback() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-wasm-web/tests_empty_filesystem_has_no_host_fallback.prpl"
    ));
    let result = run(source, "{}", "[]", 0);
    assert_eq!(
        result["stdout"], "true false false\ntrue true 5\n-1 1\n",
        "{result}"
    );
    assert_eq!(result["written_files"], json!({"out/sample.txt":"hello"}));
    let fresh = run(r"print(is_err(read(`out/sample.txt`)))", "{}", "[]", 0);
    assert_eq!(fresh["stdout"], "true\n");
}

#[test]
fn ast_and_security_reports_recover_after_parse_errors() {
    for reply in [prpl_ast("let =", FILE, 3), prpl_sec("let =", FILE)] {
        assert_eq!(response(&reply)["exit_code"], 3);
    }
    let ast = response(&prpl_ast("let count = 2\nprint(count)", FILE, 3));
    assert_eq!(ast["exit_code"], 0);
    assert!(
        ast["meta"]["bindings"].to_string().contains("count"),
        "{ast}"
    );
    let scan = response(&prpl_sec("// md5\nprint(`sha1`)", FILE));
    assert_eq!(scan["findings"].as_array().unwrap().len(), 1, "{scan}");
    assert_eq!(scan["findings"][0]["line"], 2, "{scan}");
    assert_eq!(response(&prpl_sec("print(1)", FILE))["findings"], json!([]));
}

#[test]
fn reports_include_test_output_and_coverage() {
    let suite = r"test `sample` { print(42) }";
    let report = response(&prpl_test_vm(suite, FILE, "", true, "{}", None));
    assert_eq!(report["passed"], 1, "{report}");
    assert_eq!(report["executions"], json!({"vm":{"tree":1,"slab":1}}));
    assert_eq!(report["compiler_version"], env!("CARGO_PKG_VERSION"));
    let output = report["output"].as_str().unwrap();
    assert!(output.contains("42\n"), "{output}");
    assert!(output.contains("coverage:"));
}

#[test]
fn test_requires_level_and_actual_backend_agreement() {
    let suite = "use `std/queue`\ntest `sample` { print(42) }";
    let run = |level, tier| response(&prpl_test_vm(suite, FILE, tier, false, "{}", Some(level)));
    let blocked = run(1, "");
    assert_eq!(blocked["exit_code"], 3);
    assert!(blocked["output"].as_str().unwrap().contains("E030"));
    assert_eq!(run(2, "e2e")["exit_code"], 1);
    assert_eq!(run(2, "unit")["exit_code"], 0);
    let report = prpl_test::run_test_source(FILE, suite, &TestRunConfig::default());
    assert_eq!(
        response(&test_response(FILE, &report, false))["exit_code"],
        2
    );
}

#[test]
fn equal_execution_counts_do_not_hide_output_drift() {
    let suite = "use `std/queue`\ntest `sample` { print(42) }";
    // An actual paired run establishes equal counts. A disagreement in output
    // must independently fail, even when both backends ran every trial.
    let parsed = parse(suite, FILE);
    assert!(parsed.diags.is_empty());
    let cfg = TestRunConfig {
        collect_coverage: false,
        ..TestRunConfig::default()
    };
    let mut plan = TestPlan::default();
    plan.add(FILE, &parsed.program, &cfg, None);
    let mut report = plan.run(FILE, &cfg, &mut VmExecutor, true);
    let clean = response(&test_response(FILE, &report, false));
    assert_eq!(clean["exit_code"], 0);
    assert_eq!(clean["executions"], json!({"vm":{"tree":1,"slab":1}}));
    let original = report.cases[0].clone();
    let mut changed = original.clone();
    changed.stdout = "43\n".to_owned();
    report.drift.push([original, changed]);
    let drift = response(&test_response(FILE, &report, false));
    assert_eq!(drift["exit_code"], 2);
    assert_eq!(drift["drift"][0][1]["stdout"], "43\n");
    let lines: Vec<_> = drift["output"].as_str().unwrap().lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].contains(FILE));
    assert_eq!(&lines[1..], ["tree: PASS sample", "slab: PASS sample"]);
    report.drift.clear();
    assert_eq!(response(&test_response(FILE, &report, false)), clean);
    assert_eq!(measured_ratio(0, 0), "not measured");
    assert_eq!(measured_ratio(1, 2), "50.0%");
}

#[test]
fn browser_proof_distinguishes_invalid_excluded_false_and_accepted() {
    for source in ["let =", "assume(1)"] {
        let prove_err = response(&prpl_prove(source, FILE, "{}"));
        assert_eq!(prove_err["exit_code"], 3);
        assert_eq!(prove_err["evidence"], "FAILED");
        let rejected = run(source, "{}", "[]", 0);
        assert_eq!(rejected["exit_code"], 3, "{rejected}");
        assert_eq!(rejected["steps"], 0);
    }
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-wasm-web/tests_browser_proof_distinguishes_invalid_excluded_fal.prpl"
    ));
    let reply = response(&prpl_prove(source, FILE, "{}"));
    assert_eq!(reply["failed"], 2, "{reply}");
    assert_eq!(reply["proved"], 0);
    assert_eq!(reply["sampled_pass"], 1);
    assert_eq!(reply["proof_kind"], "bounded_sampling");
    assert_eq!(reply["evidence"], "FAILED");
    assert_eq!(
        response(&prpl_prove("print(1)", FILE, "{}"))["evidence"],
        "UNKNOWN"
    );
    for status in ["INCONCLUSIVE", "FAILED wrong", "BOUNDED_PASS right"] {
        assert!(reply["output"].as_str().unwrap().contains(status));
    }
    let valid = parse("assert(true)", FILE);
    assert_eq!(
        bounded_trials(&valid.program, FILE, &BTreeMap::new()),
        Ok(32)
    );
}

#[test]
fn proof_inputs_are_isolated_and_the_clock_uses_nanoseconds() {
    let files = BTreeMap::from([("data.txt".into(), "data".into())]);
    let first = inputs::proof_session(FILE, &files, 1);
    let second = inputs::proof_session(FILE, &files, 2);
    assert!(first.sandbox_fs && first.virtual_only && first.proof_trial);
    assert_eq!(first.source_file, Some(FILE.into()));
    assert_eq!(first.stdin_lines, Some(vec![]));
    assert_eq!(first.virtual_files, files);
    assert_ne!(first.seed, second.seed);
    assert_eq!(inputs::nanos(1234.5), 1_234_500_000);
    let clock = first.clock_ns.unwrap();
    let start = clock();
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert!(clock() - start >= 1_000_000);
}

#[test]
fn scheduling_traces_are_independent_of_tree_shaking() {
    let source = "for i in 0..3 cap 2 { print(i) }";
    for flags in 0..4 {
        let reply = run(source, "{}", "[]", flags);
        assert_eq!(reply["exit_code"], 0, "{reply}");
        assert_eq!(
            reply["stderr"].as_str().unwrap().contains("on worker"),
            matches!(flags, 1 | 3),
            "{reply}"
        );
        assert!(
            reply["otel_spans"]
                .as_array()
                .unwrap()
                .iter()
                .any(|span| span["name"] == "program")
        );
    }
    let report = response(&prpl_profile("print(7)", FILE, "{}"));
    assert!(
        report["output"]
            .as_str()
            .unwrap()
            .starts_with("7\nprofile:")
    );
    let scan = response(&prpl_sec("let r = read(`x`)\ndb.query(r)\n", FILE));
    assert_eq!(scan["findings"][0]["code"], "E016", "{scan}");
}

#[test]
fn project_inspection_honors_the_entry_directory_and_manifest() {
    let files = json!({
        "nested/pkg.toml": "",
        "nested/model.prpl": "type Record = { name: text }\nfn used(): int { return 1 }\nfn dead(): int { return 2 }",
        "nested/main.prpl": "broken !",
        "nested/model_test.prpl": "broken !",
        "other/model.prpl": "broken !",
        "model.prpl": "broken !"
    });
    let text = "print(used())";
    let name = "nested/main.prpl";
    let ast = response(&prpl_project_ast(text, name, 1, &files.to_string()));
    assert_eq!(ast["meta"]["types"], json!(["Record"]));
    let shake = response(&prpl_project_shake(text, name, &files.to_string()));
    let output = shake["output"].as_str().unwrap();
    assert!(output.contains("removed main.dead "));
    assert!(!output.contains("removed main.used "));
    let mut broken = files;
    broken["nested/model.prpl"] = json!("type Broken = {");
    assert_eq!(
        response(&prpl_project_ast(text, name, 1, &broken.to_string()))["exit_code"],
        3
    );
    broken.as_object_mut().unwrap().remove("nested/pkg.toml");
    assert_eq!(
        response(&prpl_project_ast(text, name, 1, &broken.to_string()))["exit_code"],
        0
    );
}

#[test]
fn browser_wasm_multi_session_and_cross_program_isolation() {
    // Session A writes a private key into a board and reads a private virtual file.
    let prog_a = "use `std/board`\nlet b: Board<text> = board.open(`tenant_state`)\nlet secret = read(`secret.txt`) as text or `none`\nboard.put(b, `secret`, secret)\nprint(board.get(b, `secret`) or `empty`)\n";
    let files_a = json!({ "secret.txt": "session-a-top-secret" }).to_string();
    let out_a = response(&prpl_run_vm(prog_a, FILE, 2, &files_a, "[]", "", false));
    assert_eq!(out_a["exit_code"], 0, "{out_a}");
    assert_eq!(out_a["stdout"], "session-a-top-secret\n");

    // Session B runs a separate program using the SAME board name and file name;
    // it must see neither Session A's board state nor Session A's virtual file.
    let prog_b = "use `std/board`\nlet b: Board<text> = board.open(`tenant_state`)\nlet leaked_board = board.get(b, `secret`) or `clean`\nlet leaked_file = read(`secret.txt`) as text or `clean`\nprint(`{leaked_board}:{leaked_file}`)\n";
    let out_b = response(&prpl_run_vm(prog_b, FILE, 2, "{}", "[]", "", false));
    assert_eq!(out_b["exit_code"], 0, "{out_b}");
    assert_eq!(out_b["stdout"], "clean:clean\n");

    // Verify web_multi_session proves cleanly inside Browser WASM too.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let src = std::fs::read_to_string(root.join("examples/web_multi_session/main.prpl")).unwrap();
    let toml = std::fs::read_to_string(root.join("examples/web_multi_session/pkg.toml")).unwrap();
    let files = json!({ "pkg.toml": toml }).to_string();
    let proved = response(&prpl_prove(&src, "main.prpl", &files));
    assert_eq!(proved["exit_code"], 0, "{proved}");
    assert_eq!(proved["proved"], 0, "{proved}");
    assert_eq!(proved["sampled_pass"], 3, "{proved}");
    assert_eq!(proved["proof_kind"], "bounded_sampling", "{proved}");
    assert_eq!(proved["evidence"], "BOUNDED", "{proved}");
    assert_ne!(proved["evidence"], "PROVED", "{proved}");
}

#[test]
fn syntax_errors_precede_browser_test_level_checks_and_recover() {
    let run = |source, level| response(&prpl_test_vm(source, FILE, "unit", false, "{}", level));
    let broken = "use `std/queue`\nlet =";
    let failed = run(broken, Some(1));
    assert_eq!(failed["exit_code"], 3);
    assert!(!failed["diagnostics"].as_array().unwrap().is_empty());
    assert!(!failed["output"].as_str().unwrap().contains("E030"));
    assert_eq!(failed, run(broken, Some(2)));

    let fixed = "use `std/queue`\ntest `ok` { print(7) }";
    let blocked = run(fixed, Some(1));
    assert_eq!(blocked["exit_code"], 3);
    assert!(blocked["output"].as_str().unwrap().contains("E030"));
    let recovered = run(fixed, None);
    assert_eq!(recovered["exit_code"], 0);
    assert_eq!(recovered["passed"], 1);
    assert_eq!(recovered["executions"], json!({"vm":{"tree":1,"slab":1}}));
}

#[test]
fn source_graph_keeps_incidence_order_and_isolates_edits() {
    let graph = response(&prpl_hypergraph(
        "fn f(x: int): int {\n if x > 0 { return x }\n return 0\n}",
        FILE,
    ));
    let rows = graph["relations"].as_array().unwrap();
    assert_eq!(graph["edges"], rows.len());
    assert!(rows.contains(&json!([
        "idx:branch",
        "file_ast:session.prpl",
        "decl_raw:file_ast:session.prpl::f",
        "line:2"
    ])));
    let edited = response(&prpl_hypergraph("", FILE));
    assert_eq!(edited["edges"], 1);
    assert_eq!(edited["relations"][0][0], "idx:file_ast");
    assert_eq!(edited["relations"][0][1], "file_ast:session.prpl");
    assert_eq!(edited["relations"][0][3], "loc_bucket:ok");
}

#[test]
fn browser_test_runner_executes_self_signed_cert_generation() {
    let suite = "use `std/cert`\ntest `tls cert` {\n  let c = cert.generate_self_signed(`api.internal`, [`api.internal`], 365) or exit `cert failed`\n  assert(cert.verify_hostname(c.cert_pem, `api.internal`) or false, `hostname`)\n  assert(c.cert_pem.contains(`BEGIN CERTIFICATE`), `pem`)\n}\n";
    let report = response(&prpl_test_vm(suite, FILE, "", false, "{}", Some(2)));
    assert_eq!(report["exit_code"], 0, "{report}");
    assert_eq!(report["passed"], 1, "{report}");
    assert_eq!(report["failed"], 0, "{report}");
    assert_eq!(report["executions"], json!({"vm":{"tree":1,"slab":1}}));
}
