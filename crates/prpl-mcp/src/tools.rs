//! Read-only MCP tool catalog and dispatchers backed by PRPL compiler and hypergraph APIs.

use crate::jail::resolve_jailed_path;
use crate::protocol::{ERR_INTERNAL, ERR_INVALID_PARAMS, RpcError};
use crate::{McpConfig, McpServer};
use prpl_backend_smt::prove_program;
use prpl_check::{check_compliance_and_security_at_level, check_program};
use prpl_lsp::LspServer;
use prpl_pkg::{extract_api_surface, load_manifest, load_package};
use prpl_query::debt::{DebtMode, DebtThresholds, analyze_debt};
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::unified_analyzer::{AnalysisConfig, analyze_workspace_with_config};
use prpl_query::{QueryDb, SqliteHyperGraph, default_repo_hypergraph_path};
use prpl_syntax::parse;
use prpl_test::{TestRunConfig, run_test_source};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

/// Return the MCP `tools/list` catalog of read-only PRPL tools.
pub fn list_tools() -> Value {
    let specs = [
        (
            "prpl_check",
            "Run static type and syntax check on a .prpl file",
        ),
        (
            "prpl_test_cached",
            "Run PRPL tests with red-green QueryDb memoization",
        ),
        (
            "prpl_prove",
            "Verify prove blocks in a .prpl file using vendored Z3",
        ),
        (
            "prpl_sec",
            "Run PRPL compliance and security checks on a .prpl file",
        ),
        ("prpl_sig", "Emit compact package API and memory signature"),
        (
            "prpl_graph_triage",
            "Query fail-closed hypergraph triage entries",
        ),
        (
            "prpl_graph_analyze",
            "Run unified hypergraph analyzer over the workspace",
        ),
        (
            "prpl_graph_debt",
            "Run hypergraph modularity/conductance technical debt advisor",
        ),
        (
            "prpl_lsp_query",
            "Query in-process PRPL LSP hover or diagnostics for a file",
        ),
    ];
    let tools: Vec<Value> = specs
        .into_iter()
        .map(|(name, desc)| {
            json!({
                "name": name,
                "description": desc,
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "line": { "type": "integer" },
                        "character": { "type": "integer" },
                        "limit": { "type": "integer" },
                        "mode": { "type": "string" },
                    },
                }
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// Run `work` on a worker thread and enforce `timeout` cooperatively via `mpsc::recv_timeout`.
///
/// Returns JSON-RPC internal error (`-32603`) at the deadline without waiting for hung work to
/// finish.
pub fn run_with_timeout<T, F>(timeout: Duration, name: &str, work: F) -> Result<T, RpcError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, RpcError> + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        let _ = tx.send(outcome);
    });
    match rx.recv_timeout(timeout) {
        Ok(Ok(res)) => res,
        Ok(Err(_)) => Err(RpcError::new(
            ERR_INTERNAL,
            format!("tool `{name}` panicked during execution"),
        )),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(RpcError::new(
            ERR_INTERNAL,
            format!(
                "tool `{name}` exceeded timeout of {} ms",
                timeout.as_millis()
            ),
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(RpcError::new(
            ERR_INTERNAL,
            format!("tool `{name}` worker terminated unexpectedly"),
        )),
    }
}

fn dispatch_stateless_tool(
    config: &McpConfig,
    name: &str,
    args: &Value,
) -> Result<Value, RpcError> {
    match name {
        "prpl_check" => tool_check(config, args),
        "prpl_prove" => tool_prove(config, args),
        "prpl_sec" => tool_sec(config, args),
        "prpl_sig" => tool_sig(config, args),
        "prpl_graph_triage" => tool_graph_triage(config, args),
        "prpl_graph_analyze" => tool_graph_analyze(config, args),
        "prpl_graph_debt" => tool_graph_debt(config, args),
        other => Err(RpcError::new(
            ERR_INVALID_PARAMS,
            format!("unknown MCP tool: {other}"),
        )),
    }
}

fn dispatch_with_timeout(
    server: &mut McpServer,
    name: &str,
    args: Value,
) -> Result<Value, RpcError> {
    let config = server.config.clone();
    let timeout = config.timeout();
    match name {
        "prpl_test_cached" => {
            let mut db = std::mem::replace(
                &mut server.query_db,
                QueryDb::new(prpl_query::current_exe_sha256()),
            );
            let (returned_db, payload) = run_with_timeout(timeout, name, move || {
                let res = tool_test_cached(&config, &mut db, &args);
                Ok((db, res))
            })?;
            server.query_db = returned_db;
            payload
        }
        "prpl_lsp_query" => {
            let mut lsp = std::mem::take(&mut server.lsp);
            let (returned_lsp, payload) = run_with_timeout(timeout, name, move || {
                let res = tool_lsp_query(&config, &mut lsp, &args);
                Ok((lsp, res))
            })?;
            server.lsp = returned_lsp;
            payload
        }
        "prpl_check" | "prpl_prove" | "prpl_sec" | "prpl_sig" | "prpl_graph_triage"
        | "prpl_graph_analyze" | "prpl_graph_debt" => {
            let tool_name = name.to_owned();
            run_with_timeout(timeout, name, move || {
                dispatch_stateless_tool(&config, &tool_name, &args)
            })
        }
        other => Err(RpcError::new(
            ERR_INVALID_PARAMS,
            format!("unknown MCP tool: {other}"),
        )),
    }
}

/// Dispatch `tools/call` for a named read-only PRPL tool.
pub fn call_tool(server: &mut McpServer, params: &Value) -> Result<Value, RpcError> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::new(ERR_INVALID_PARAMS, "missing string `name` parameter"))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let payload = dispatch_with_timeout(server, name, args)?;
    let text = serde_json::to_string_pretty(&payload).unwrap_or_default();
    Ok(json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": payload,
        "isError": false,
    }))
}

fn require_jailed_arg(
    config: &McpConfig,
    args: &Value,
    default_rel: Option<&str>,
) -> Result<PathBuf, RpcError> {
    let rel = match args.get("path").and_then(Value::as_str) {
        Some(p) => p,
        None => default_rel
            .ok_or_else(|| RpcError::new(ERR_INVALID_PARAMS, "missing string `path` argument"))?,
    };
    resolve_jailed_path(&config.root, rel)
}

fn read_prpl_file(path: &std::path::Path) -> Result<(String, String), RpcError> {
    let src = std::fs::read_to_string(path)
        .map_err(|e| RpcError::new(ERR_INVALID_PARAMS, format!("cannot read file: {e}")))?;
    Ok((path.display().to_string(), src))
}

fn tool_check(config: &McpConfig, args: &Value) -> Result<Value, RpcError> {
    let path = require_jailed_arg(config, args, None)?;
    let (label, src) = read_prpl_file(&path)?;
    let parsed = parse(&src, &label);
    let mut diags = parsed.diags;
    if diags.is_empty() {
        let checked = check_program(&parsed.program, &label);
        diags.extend(checked.diags);
    }
    let ok = !diags
        .iter()
        .any(|d| d.severity == prpl_diag::Severity::Error);
    Ok(json!({ "ok": ok, "file": label, "diagnostics": diags }))
}

fn tool_test_cached(
    config: &McpConfig,
    query_db: &mut QueryDb,
    args: &Value,
) -> Result<Value, RpcError> {
    let path = require_jailed_arg(config, args, None)?;
    let (label, src) = read_prpl_file(&path)?;
    let base_dir = path.parent().unwrap_or(&config.root).to_path_buf();
    let timeout_ms = config.timeout_ms;
    let (bytes, status) = query_db.eval("mcp:test", &label, &src, 0, || {
        let cfg = TestRunConfig {
            base_dir: base_dir.clone(),
            timeout_ms,
            ..TestRunConfig::default()
        };
        let rep = run_test_source(&label, &src, &cfg);
        let passed = rep.cases.iter().filter(|c| c.passed).count();
        let failed = rep.cases.len().saturating_sub(passed);
        let summary = json!({
            "ok": rep.is_ok(),
            "passed": passed,
            "failed": failed,
            "file": label,
        });
        serde_json::to_vec(&summary).unwrap_or_default()
    });
    let mut parsed: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
    if let Some(obj) = parsed.as_object_mut() {
        obj.insert("cache_status".to_owned(), json!(format!("{status:?}")));
    }
    Ok(parsed)
}

/// Format SMT proof outcomes into a fail-closed MCP tool payload.
///
/// Only `ProofStatus::Proved` satisfies `ok == true`; `Unknown`, `Bounded`,
/// `Counterexample`, `Empty`, and `Unreachable` all fail closed (`ok == false`).
pub fn format_prove_outcomes(outcomes: &[prpl_backend_smt::ProveOutcome]) -> Value {
    let results: Vec<Value> = outcomes
        .iter()
        .map(|o| {
            json!({
                "name": o.name,
                "status": format!("{:?}", o.status),
                "proved": o.proved,
                "obligations": o.obligations,
            })
        })
        .collect();
    let ok = outcomes
        .iter()
        .all(|o| matches!(o.status, prpl_backend_smt::ProofStatus::Proved));
    json!({ "ok": ok, "obligations": results })
}

fn tool_prove(config: &McpConfig, args: &Value) -> Result<Value, RpcError> {
    let path = require_jailed_arg(config, args, None)?;
    let (label, src) = read_prpl_file(&path)?;
    let parsed = parse(&src, &label);
    if !parsed.diags.is_empty() {
        return Ok(json!({ "ok": false, "diagnostics": parsed.diags }));
    }
    let checked = check_program(&parsed.program, &label);
    if checked
        .diags
        .iter()
        .any(|d| d.severity == prpl_diag::Severity::Error)
    {
        return Ok(json!({ "ok": false, "diagnostics": checked.diags }));
    }
    let outcomes = prove_program(&parsed.program);
    Ok(format_prove_outcomes(&outcomes))
}

fn tool_sec(config: &McpConfig, args: &Value) -> Result<Value, RpcError> {
    let path = require_jailed_arg(config, args, None)?;
    let (label, src) = read_prpl_file(&path)?;
    let parsed = parse(&src, &label);
    if !parsed.diags.is_empty() {
        return Ok(json!({ "ok": false, "diagnostics": parsed.diags }));
    }
    let level = args
        .get("level")
        .and_then(Value::as_u64)
        .and_then(|v| u8::try_from(v).ok())
        .unwrap_or(2);
    let (_, diags) = check_compliance_and_security_at_level(
        &parsed.program,
        &prpl_pkg::ComplianceConfig::default(),
        level,
        &label,
    );
    let ok = !diags
        .iter()
        .any(|d| d.severity == prpl_diag::Severity::Error);
    Ok(json!({ "ok": ok, "file": label, "diagnostics": diags }))
}

fn tool_sig(config: &McpConfig, args: &Value) -> Result<Value, RpcError> {
    let dir = require_jailed_arg(config, args, Some("."))?;
    let manifest =
        load_manifest(&dir).map_err(|d| RpcError::new(ERR_INVALID_PARAMS, d.format_plain()))?;
    let pkg = manifest
        .package
        .as_ref()
        .ok_or_else(|| RpcError::new(ERR_INVALID_PARAMS, "pkg.toml missing [package] section"))?;
    let (loaded, _) = load_package(&dir, &pkg.name, false);
    let surface = extract_api_surface(&loaded, &manifest);
    let mut sig = String::new();
    let _ = writeln!(sig, "# package {}@{}", pkg.name, pkg.version);
    for (name, t) in &surface.types {
        let _ = writeln!(sig, "export type {name} = {}", t.repr);
    }
    for (name, fns) in &surface.functions {
        for f in fns {
            let ret = f.ret_ok.as_deref().unwrap_or("void");
            let _ = writeln!(sig, "export fn {name}(..): {ret}");
        }
    }
    Ok(json!({ "package": pkg.name, "version": pkg.version, "signature": sig }))
}

fn open_repo_graph(config: &McpConfig) -> Result<Option<SqliteHyperGraph>, RpcError> {
    let db_path = default_repo_hypergraph_path(&config.root);
    if !db_path.is_file() {
        return Ok(None);
    }
    SqliteHyperGraph::open(&db_path)
        .map(Some)
        .map_err(|e| RpcError::new(ERR_INTERNAL, format!("cannot open hypergraph DB: {e}")))
}

fn tool_graph_triage(config: &McpConfig, args: &Value) -> Result<Value, RpcError> {
    let Some(store) = open_repo_graph(config)? else {
        return Ok(json!({ "indexed": false, "entries": [] }));
    };
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(20)
        .min(100);
    let entries = store
        .query_fail_closed_triage(&config.root, prpl_query::current_exe_sha256(), limit)
        .map_err(|e| RpcError::new(ERR_INTERNAL, format!("triage query failed: {e}")))?;
    Ok(json!({ "indexed": true, "entries": entries }))
}

fn tool_graph_analyze(config: &McpConfig, _args: &Value) -> Result<Value, RpcError> {
    let Some(store) = open_repo_graph(config)? else {
        return Ok(json!({ "indexed": false, "findings": [] }));
    };
    let cfg = AnalysisConfig::load_from_workspace(&config.root)
        .unwrap_or_else(|_| AnalysisConfig::default());
    let report = analyze_workspace_with_config(&store, &config.root, cfg)
        .map_err(|e| RpcError::new(ERR_INTERNAL, format!("graph analyze failed: {e}")))?;
    Ok(serde_json::to_value(&report).unwrap_or_else(|_| json!({})))
}

fn tool_graph_debt(config: &McpConfig, args: &Value) -> Result<Value, RpcError> {
    let Some(store) = open_repo_graph(config)? else {
        return Ok(json!({ "indexed": false, "recommendations": [] }));
    };
    let mode = match args.get("mode").and_then(Value::as_str) {
        Some("split") => DebtMode::Split,
        Some("join") => DebtMode::Join,
        _ => DebtMode::All,
    };
    let csr = PackedCsrGraph::from_sqlite(&store)
        .map_err(|e| RpcError::new(ERR_INTERNAL, format!("cannot build CSR: {e}")))?;
    let report = analyze_debt(&csr, &DebtThresholds::default(), mode);
    Ok(serde_json::to_value(&report).unwrap_or_else(|_| json!({})))
}

fn tool_lsp_query(
    config: &McpConfig,
    lsp: &mut LspServer,
    args: &Value,
) -> Result<Value, RpcError> {
    let path = require_jailed_arg(config, args, None)?;
    let (_, src) = read_prpl_file(&path)?;
    let uri = format!("file://{}", path.display());
    let open = json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": uri,
                "languageId": "prpl",
                "version": 1,
                "text": src,
            }
        }
    });
    let diags = lsp.handle_message(&open);
    let mut out = BTreeMap::new();
    out.insert("uri".to_owned(), json!(uri));
    out.insert("notifications".to_owned(), json!(diags));
    if let (Some(line), Some(character)) = (
        args.get("line").and_then(Value::as_u64),
        args.get("character").and_then(Value::as_u64),
    ) {
        let hover_req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character },
            }
        });
        let hover_resp = lsp.handle_message(&hover_req);
        out.insert("hover".to_owned(), json!(hover_resp));
    }
    Ok(json!(out))
}
