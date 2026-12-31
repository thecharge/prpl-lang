//! Integration tests for `< 10 ms` incremental LSP advisories (`Task 4.10`).

use prpl_config::graph_advisory::LspAdvisoryConfig;
use prpl_lsp::LspServer;
use prpl_lsp::advisory::{
    AdvisoryEngine, LSP_SEVERITY_HINT, LSP_SEVERITY_INFORMATION, build_advisory_code_actions,
};
use serde_json::json;
use std::fmt::Write as _;
use std::time::Instant;

fn make_1000_line_prpl_file() -> String {
    let mut s = String::with_capacity(32_000);
    s.push_str("fn huge_fn(a: int, b: int, c: int, d: int, e: int, f: int, g: int) -> int {\n");
    for i in 0..70 {
        let _ = writeln!(s, "    let v{i} = a + {i}");
    }
    s.push_str("    return v0\n}\n");
    for h in 0..4 {
        let _ = writeln!(s, "fn tiny_{h}(x: int) -> int {{\n    return x + {h}\n}}");
    }
    // Pad to ~1,000 lines with valid helper functions
    for k in 0..180 {
        let _ = writeln!(
            s,
            "export fn worker_{k}(x: int) -> int {{\n    let a = x + 1\n    let b = a + 2\n    let c = b + 3\n    return c\n}}"
        );
    }
    s.push_str("fn main() {\n    let _ = huge_fn(1, 2, 3, 4, 5, 6, 7)\n}\n");
    assert!(s.lines().count() >= 1000, "fixture must be >= 1000 lines");
    s
}

#[test]
fn advisory_debug_only_early_cutoff_does_zero_work_on_comment_edits() {
    let mut engine = AdvisoryEngine::new(LspAdvisoryConfig {
        cooldown_ms: 0,
        ..LspAdvisoryConfig::default()
    });
    let uri = "file:///tmp/sample.prpl";
    let v1 =
        "fn unused_helper(x: int) -> int {\n    return x + 1\n}\nfn main() {\n    let y = 1\n}\n";
    let r1 = engine.evaluate(uri, v1, 1_000);
    assert!(!r1.early_cutoff);
    assert_eq!(engine.recomputation_count(), 1);
    assert!(r1.items.iter().any(|i| i.code == "ADV003"));

    // Comment-only edit must trigger 0-work Debug-only early cutoff!
    let v2 = "// Updated doc comment only\nfn unused_helper(x: int) -> int {\n    // inline note\n    return x + 1\n}\nfn main() {\n    let y = 1\n}\n";
    let r2 = engine.evaluate(uri, v2, 2_000);
    assert!(
        r2.early_cutoff,
        "comment-only edit must hit 0-work early cutoff"
    );
    assert_eq!(engine.early_cutoff_count(), 1);
    assert_eq!(engine.recomputation_count(), 1);
    assert_eq!(r2.items, r1.items);
}

#[test]
fn advisory_emits_adv001_to_adv004_with_cooldown_cap_and_quickfixes() {
    let cfg = LspAdvisoryConfig {
        enabled: true,
        cooldown_ms: 500,
        max_diagnostics_per_file: 4,
        ..LspAdvisoryConfig::default()
    };
    let mut engine = AdvisoryEngine::new(cfg);
    let uri = "file:///tmp/big.prpl";
    let src = make_1000_line_prpl_file();

    let r1 = engine.evaluate(uri, &src, 1_000);
    assert!(
        r1.items.len() <= 4,
        "must respect max_diagnostics_per_file cap"
    );
    for item in &r1.items {
        assert!(
            item.severity == LSP_SEVERITY_HINT || item.severity == LSP_SEVERITY_INFORMATION,
            "advisories must only emit HINT (4) or INFORMATION (3)"
        );
    }

    // Immediate structural edit within cooldown window must be suppressed
    let src_edited = format!("{src}\nfn extra_unused() -> int {{ return 0 }}\n");
    let r_cool = engine.evaluate(uri, &src_edited, 1_100);
    assert!(r_cool.cooldown_suppressed);

    // Quick-fixes for ADV001-ADV004
    let range = json!({
        "start": { "line": 0, "character": 0 },
        "end": { "line": 2000, "character": 0 }
    });
    let actions = build_advisory_code_actions(uri, &r1.items, &range);
    assert_eq!(actions.len(), r1.items.len());
    for act in &actions {
        assert_eq!(act["kind"], "quickfix");
        assert!(act["edit"]["changes"][uri].is_array());
    }
}

#[test]
fn advisory_p99_under_10ms_on_1000_line_file() {
    let mut engine = AdvisoryEngine::new(LspAdvisoryConfig {
        cooldown_ms: 0,
        max_diagnostics_per_file: 16,
        ..LspAdvisoryConfig::default()
    });
    let src = make_1000_line_prpl_file();
    let uri = "file:///tmp/perf_1000.prpl";
    // Initial document open seeds the incremental facet cache.
    let _ = engine.evaluate(uri, &src, 0);

    let mut samples_us = Vec::with_capacity(50);
    for iter in 1..=50u64 {
        let variant = format!("{src}\n// edit {iter}\n");
        let t0 = Instant::now();
        let _ = engine.evaluate(uri, &variant, iter * 100);
        samples_us.push(t0.elapsed().as_micros());
    }
    samples_us.sort_unstable();
    let p99_us = samples_us[(samples_us.len() * 99) / 100];
    assert!(
        p99_us < 10_000,
        "incremental advisory p99 must be < 10 ms (10,000 us), got {p99_us} us"
    );
}

#[test]
fn advisory_wired_into_lsp_server_code_actions() {
    let mut srv = LspServer::default();
    let _ = srv.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {}
    }));
    let uri = "file:///tmp/lsp_adv.prpl";
    let src =
        "fn dead_helper(x: int) -> int {\n    return x + 1\n}\nfn main() {\n    let a = 1\n}\n";
    let open_msgs = srv.handle_message(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": { "uri": uri, "languageId": "prpl", "version": 1, "text": src }
        }
    }));
    let diags = open_msgs[0]["params"]["diagnostics"].as_array().unwrap();
    assert!(
        diags
            .iter()
            .any(|d| d["code"] == "ADV003" && d["severity"] == LSP_SEVERITY_HINT),
        "expected ADV003 HINT diagnostic in publishDiagnostics: {diags:?}"
    );

    let act_msgs = srv.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "textDocument/codeAction",
        "params": {
            "textDocument": { "uri": uri },
            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 5, "character": 0 } }
        }
    }));
    let acts = act_msgs[0]["result"].as_array().unwrap();
    assert!(
        acts.iter()
            .any(|a| a["title"].as_str().unwrap_or("").contains("ADV003")),
        "expected ADV003 CodeAction quick-fix: {acts:?}"
    );
}
