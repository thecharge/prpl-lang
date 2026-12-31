//! Adversarial security regression tests for `prpl-mcp`:
//! - Symlinked `pkg.toml` escape is rejected on `resources/read`.
//! - Non-`Proved` SMT outcomes (`Unknown`, `Bounded`, `Empty`, `Unreachable`, `Counterexample`)
//!   always fail closed (`ok: false`) on `prpl_prove`.

use prpl_backend_smt::{ProofStatus, ProveOutcome, SolverKind};
use prpl_mcp::{McpConfig, McpServer, protocol, tools::format_prove_outcomes};
use prpl_test_support::{ManifestBuilder, TempWorkspace};
use serde_json::{Value, json};

fn call(server: &mut McpServer, req: Value) -> Value {
    let line = serde_json::to_string(&req).unwrap();
    drop(req);
    server
        .handle_line(&line)
        .expect("expected JSON-RPC response")
}

fn synthetic_outcome(name: &str, status: ProofStatus) -> ProveOutcome {
    ProveOutcome {
        status,
        line: 1,
        name: name.to_owned(),
        proved: status == ProofStatus::Proved,
        obligations: 1,
        solver: SolverKind::VendoredZ3,
        counterexample: None,
        smt2: String::new(),
    }
}

#[cfg(unix)]
#[test]
fn resources_read_manifest_rejects_symlink_escape_outside_root() {
    let ws = TempWorkspace::new("prpl-mcp-manifest-jail");
    let outside = TempWorkspace::new("prpl-mcp-manifest-outside");
    let leaked = ManifestBuilder::new("leaked", "0.1.0").build_toml();
    outside.write_file("secret.toml", &leaked);

    let link = ws.path().join(prpl_constants::MANIFEST_FILE);
    std::os::unix::fs::symlink(outside.path().join("secret.toml"), &link).unwrap();

    let cfg = McpConfig::new(ws.path(), 10_000).unwrap();
    let mut server = McpServer::new(cfg);

    let resp = call(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 101,
            "method": "resources/read",
            "params": { "uri": "prpl://workspace/manifest" }
        }),
    );
    assert_eq!(
        resp["error"]["code"],
        protocol::ERR_INVALID_PARAMS,
        "symlinked pkg.toml escape must fail closed with -32602: {resp}"
    );
    assert!(
        resp["result"].is_null(),
        "symlinked pkg.toml must not leak file contents: {resp}"
    );
}

#[test]
fn tool_prove_fails_closed_on_unknown_smt_outcome() {
    let ws = TempWorkspace::new("prpl-mcp-prove-unknown");
    ws.write_file(
        "unknown_proof.prpl",
        "prove `wide_unknown` {\n    let x: u128 = 1\n    assert((x << 96) == 0)\n}\n",
    );

    let cfg = McpConfig::new(ws.path(), 15_000).unwrap();
    let mut server = McpServer::new(cfg);

    let resp = call(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 102,
            "method": "tools/call",
            "params": {
                "name": "prpl_prove",
                "arguments": { "path": "unknown_proof.prpl" }
            }
        }),
    );
    let content = &resp["result"]["structuredContent"];
    assert_eq!(
        content["obligations"][0]["status"], "Unknown",
        "expected Unknown solver status: {resp}"
    );
    assert_eq!(
        content["ok"], false,
        "Unknown proof outcome must fail closed (ok: false): {resp}"
    );
}

#[test]
fn format_prove_outcomes_only_accepts_proved() {
    for non_proved in [
        ProofStatus::Unknown,
        ProofStatus::Bounded,
        ProofStatus::Counterexample,
        ProofStatus::Empty,
        ProofStatus::Unreachable,
    ] {
        let single = format_prove_outcomes(&[synthetic_outcome("p", non_proved)]);
        assert_eq!(
            single["ok"], false,
            "status {non_proved:?} must fail closed"
        );

        let mixed = format_prove_outcomes(&[
            synthetic_outcome("ok_one", ProofStatus::Proved),
            synthetic_outcome("bad_one", non_proved),
        ]);
        assert_eq!(
            mixed["ok"], false,
            "mixed [Proved, {non_proved:?}] must fail closed"
        );
    }

    let proved = format_prove_outcomes(&[synthetic_outcome("ok_one", ProofStatus::Proved)]);
    assert_eq!(proved["ok"], true);
}
