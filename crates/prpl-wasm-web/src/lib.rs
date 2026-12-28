//! Browser WebAssembly entrypoints compiling the real Rust PRPL compiler,
//! static checker, Tier-0 VM, test/mutation runner, `wasm-lite` browser-JIT
//! encoder, and JSON-RPC 2.0 `LspServer` to `wasm32-unknown-unknown` (`Task 9.5`).

use prpl_backend_wasm_lite::emit_wasm_and_wat;
use prpl_check::{
    ClusterConfig, ast_metadata_to_json, check_compliance_with_policy, check_level_gates,
    check_memory_boundaries, check_program, check_program_with_soundness,
};
use prpl_diag::{Diagnostic, Severity, apply_patches, cli_message};
use prpl_expand::shake_program;
use prpl_lsp::LspServer;
use prpl_pir::lower_program;
use prpl_pkg::ComplianceConfig;
use prpl_syntax::{format_source, is_canonical, parse};
use prpl_test::runner::{TestPlan, VmExecutor};
use prpl_test::{TestRunConfig, TestTier, run_mutation_suite};
use prpl_vm::{VmConfig, run_program};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use wasm_bindgen::prelude::*;

mod inputs;
mod project;
use project::parse_project;
#[cfg(test)]
mod tests;

/// Stateful browser Language Server wrapping the real Rust [`LspServer`].
#[wasm_bindgen]
pub struct PrplWasmLsp {
    inner: LspServer,
}

#[wasm_bindgen]
impl PrplWasmLsp {
    /// Construct a new browser LSP instance optionally preloaded with `kb.json`.
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen requires owned Option<String> across the JS ABI.
    pub fn new(kb_json: Option<String>) -> Self {
        Self {
            inner: LspServer::with_kb_json(kb_json.as_deref()),
        }
    }

    /// Process one LSP JSON-RPC 2.0 request/notification and return a JSON array of outgoing messages.
    pub fn handle_jsonrpc(&mut self, msg_json: &str) -> String {
        let Ok(msg) = serde_json::from_str::<Value>(msg_json) else {
            return "[]".to_owned();
        };
        let responses = self.inner.handle_message(&msg);
        serde_json::to_string(&responses).unwrap_or_else(|_| "[]".to_owned())
    }
}

/// Run a PRPL program on the real Rust Tier-0 VM (`prpl-vm`) with optional virtual files.
#[wasm_bindgen]
pub fn prpl_run_vm(
    source: &str,
    file_name: &str,
    level: u8,
    files_json: &str,
    cli_args_json: &str,
    fail_stage: &str,
    trace: bool,
) -> String {
    prpl_run_vm_with_flags(
        source,
        file_name,
        level,
        files_json,
        cli_args_json,
        fail_stage,
        u8::from(trace),
    )
}

/// Run the VM with tracing (bit 0) and optional tree shaking (bit 1).
#[wasm_bindgen]
pub fn prpl_run_vm_with_flags(
    source: &str,
    file_name: &str,
    level: u8,
    files_json: &str,
    cli_args_json: &str,
    fail_stage: &str,
    flags: u8,
) -> String {
    let virtual_files = parse_string_map(files_json);
    let parsed = parse_project(source, file_name, &virtual_files);
    if !parsed.diags.is_empty() {
        return rejected_run(&parsed.diags);
    }
    let diags = run_static_checks(&parsed.program, file_name, level);
    if diags.iter().any(|d| d.severity == Severity::Error) {
        return rejected_run(&diags);
    }

    let inputs = inputs::Invocation::parse(cli_args_json);
    let mut failed_stages = BTreeSet::new();
    if !fail_stage.trim().is_empty() {
        failed_stages.insert(fail_stage.trim().to_owned());
    }
    let cfg = VmConfig {
        cli_args: inputs.args,
        stdin_lines: Some(inputs.stdin),
        env_vars: inputs.environment,
        failed_stages,
        trace_sched: flags & 1 != 0,
        otel_mode: prpl_constants::OTEL_CAPTURE.to_owned(),
        ..inputs::session(file_name, virtual_files)
    };
    let program = if inputs::tree_shaking(flags) {
        shake_program(&parsed.program, false).program
    } else {
        parsed.program
    };
    let out = run_program(&program, &cfg);
    let mut stderr = out.stderr;
    if !diags.is_empty() {
        stderr.push_str(&render_diags(&diags));
    }
    if let Some(msg) = out.exit_message {
        let _ = writeln!(stderr, "{msg}");
    }
    if let Some(fault) = out.fault {
        let _ = writeln!(
            stderr,
            "{}: {} (line {})",
            fault.code, fault.message, fault.line
        );
    }
    json!({
        "exit_code": out.exit_code,
        "stdout": out.stdout,
        "stderr": stderr,
        "diagnostics": diags,
        "written_files": out.written_files,
        "steps": out.probe.steps,
        "bytes": out.probe.bytes,
        "peak_bytes": out.peak_bytes,
        "otel_spans": serialize_otel_spans(&out.otel_spans),
    })
    .to_string()
}

fn serialize_otel_spans(spans: &[prpl_vm::VmOtelSpan]) -> Vec<Value> {
    spans
        .iter()
        .map(|s| {
            json!({
                "trace_id": s.trace_id,
                "span_id": s.span_id,
                "parent_span_id": s.parent_span_id,
                "name": s.name,
                "start_time_unix_nano": s.start_time_unix_nano,
                "end_time_unix_nano": s.end_time_unix_nano,
                "duration_ns": s.duration_ns,
                "rss_bytes": s.rss_bytes,
            })
        })
        .collect()
}

/// Compile PRPL source through `prpl-syntax` → `prpl-check` → `prpl-pir` → `prpl-backend-wasm-lite`
/// into WebAssembly 1.0 binary bytes (returned as a byte array for `new Uint8Array(...)` → `WebAssembly.compile`).
#[wasm_bindgen]
pub fn prpl_compile_wasm_lite(
    source: &str,
    file_name: &str,
    level: u8,
    files_json: &str,
    tree_shake: bool,
    optimize: bool,
) -> String {
    let virtual_files = parse_string_map(files_json);
    let parsed = parse_project(source, file_name, &virtual_files);
    if !parsed.diags.is_empty() {
        return json!({
            "ok": false,
            "error": render_diags(&parsed.diags),
            "diagnostics": parsed.diags,
        })
        .to_string();
    }
    let extra = run_static_checks(&parsed.program, file_name, level);
    if extra.iter().any(|d| d.severity == Severity::Error) {
        return json!({
            "ok": false,
            "error": render_diags(&extra),
            "diagnostics": extra,
        })
        .to_string();
    }
    let program = if tree_shake {
        shake_program(&parsed.program, false).program
    } else {
        parsed.program
    };
    let checked = check_program(&program, file_name);
    let mut pir = lower_program(&program, &checked);
    if optimize {
        pir = match prpl_opt::optimize_pir(&pir) {
            Ok((pir, _)) => pir,
            Err(error) => {
                return json!({"ok": false, "error": error, "diagnostics": extra}).to_string();
            }
        };
    }
    match emit_wasm_and_wat(&pir) {
        Ok((bytes, wat)) => json!({
            "ok": true,
            "wasm_bytes": bytes,
            "wat": wat,
            "size": bytes.len(),
            "diagnostics": extra,
        })
        .to_string(),
        Err(e) => json!({
            "ok": false,
            "error": e,
            "diagnostics": extra,
        })
        .to_string(),
    }
}

/// Run `prpl check` static diagnostics at `level` (supporting multi-file `files_json`).
#[wasm_bindgen]
pub fn prpl_check(source: &str, file_name: &str, level: u8, files_json: &str) -> String {
    let virtual_files = parse_string_map(files_json);
    let parsed = parse_project(source, file_name, &virtual_files);
    if !parsed.diags.is_empty() {
        return json!({
            "exit_code": 3,
            "output": render_diags(&parsed.diags),
            "diagnostics": parsed.diags,
        })
        .to_string();
    }
    let diags = run_static_checks(&parsed.program, file_name, level);
    let has_errors = diags.iter().any(|d| d.severity == Severity::Error);
    let output = if diags.is_empty() {
        "No errors.\n".to_owned()
    } else {
        render_diags(&diags)
    };
    json!({
        "exit_code": if has_errors { 3 } else { 0 },
        "output": output,
        "diagnostics": diags,
    })
    .to_string()
}

/// Apply all automated `prpl fix` patches from the static checker.
#[wasm_bindgen]
pub fn prpl_fix(source: &str, file_name: &str, level: u8, files_json: &str) -> String {
    let virtual_files = parse_string_map(files_json);
    let parsed = parse_project(source, file_name, &virtual_files);
    if !parsed.diags.is_empty() {
        return json!({
            "patched": source,
            "count": 0,
            "output": render_diags(&parsed.diags),
        })
        .to_string();
    }
    let diags = run_static_checks(&parsed.program, file_name, level);
    let (patched, count) = apply_patches(source, file_name, &diags);
    json!({
        "patched": patched,
        "count": count,
        "output": format!("Applied {count} fix(es).\n"),
    })
    .to_string()
}

/// Check canonical formatting and produce canonical formatted PRPL source (`prpl fmt`).
#[wasm_bindgen]
pub fn prpl_fmt(source: &str) -> String {
    let canonical = is_canonical(source);
    let formatted = format_source(source);
    json!({
        "canonical": canonical,
        "formatted": formatted,
        "output": if canonical { "canonical\n" } else { "Formatted to canonical PRPL.\n" },
    })
    .to_string()
}

/// Emit `prpl ast --json` structured metadata.
#[wasm_bindgen]
pub fn prpl_ast(source: &str, file_name: &str, level: u8) -> String {
    prpl_project_ast(source, file_name, level, "{}")
}

/// Index PRPL source into the 3-table `UUIDv7` hypergraph natively inside `wasm32`.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn prpl_hypergraph(source: &str, file_name: &str) -> String {
    let mut graph = prpl_query::HyperGraph::new();
    let rep = prpl_query::index_prpl_source(&mut graph, file_name, source);
    let relations: Vec<Vec<_>> = graph
        .edges()
        .map(|edge| {
            edge.nodes
                .iter()
                .map(|id| {
                    std::str::from_utf8(graph.node_key(id).expect("indexed graph node"))
                        .expect("UTF-8 key")
                })
                .collect()
        })
        .collect();
    let response = json!({
        "nodes": graph.node_count(),
        "edges": graph.edge_count(),
        "relations": relations,
        "lines": rep.lines,
        "calls": rep.calls,
        "contracts": rep.contracts,
        "mutable_sites": rep.mutable_sites,
        "over_cc_15": rep.over_cc_15,
        "duplicate_bodies": rep.duplicate_bodies,
        "dead_functions": rep.dead_functions,
        "trivia_digest": rep.trivia_digest,
    });
    response.to_string()
}

/// Inspect the active buffer and its package without shifting binding ranges.
#[wasm_bindgen]
pub fn prpl_project_ast(source: &str, file_name: &str, level: u8, files_json: &str) -> String {
    let (mut parsed, bindings) = prpl_syntax::parser::parse_with_bindings(source, file_name);
    project::include_siblings(&mut parsed, file_name, files_json);
    if !parsed.diags.is_empty() {
        return json!({
            "exit_code": 3,
            "output": render_diags(&parsed.diags),
            "meta": null,
        })
        .to_string();
    }
    let (mut meta, _) = check_compliance_with_policy(
        &parsed.program,
        &ComplianceConfig::for_level(level),
        level,
        file_name,
    );
    meta.bindings = bindings;
    let pretty = ast_metadata_to_json(&meta);
    json!({
        "exit_code": 0,
        "output": pretty,
        "meta": meta,
    })
    .to_string()
}

/// Run `prpl sec` security, taint, secret, and weak-crypto scan.
#[wasm_bindgen]
pub fn prpl_sec(source: &str, file_name: &str) -> String {
    let parsed = parse(source, file_name);
    if !parsed.diags.is_empty() {
        return json!({
            "exit_code": 3,
            "output": render_diags(&parsed.diags),
            "findings": parsed.diags,
        })
        .to_string();
    }
    let (_, mut findings) =
        check_compliance_with_policy(&parsed.program, &ComplianceConfig::default(), 2, file_name);
    findings.retain(|d| d.code == prpl_diag::code::E016);
    for (idx, line_txt) in source.lines().enumerate() {
        let trimmed = line_txt.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        let ln = idx + 1;
        if prpl_check::compliance::source_has_secret(line_txt) {
            findings.push(prpl_diag::security::source_secret(file_name, ln));
        }
        let lower = line_txt.to_ascii_lowercase();
        if lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| matches!(tok, "md5" | "sha1" | "des" | "rc4" | "ecb"))
        {
            findings.push(prpl_diag::security::weak_cryptography(file_name, ln));
        }
    }
    let mut output = render_diags(&findings);
    let _ = writeln!(output, "{} security finding(s).", findings.len());
    let exit_code = i32::from(findings.iter().any(|f| f.code.starts_with('E')));
    json!({
        "exit_code": exit_code,
        "output": output,
        "findings": findings,
    })
    .to_string()
}

/// Run `prpl shake` dead-code reachability analysis.
#[wasm_bindgen]
pub fn prpl_shake(source: &str, file_name: &str) -> String {
    prpl_project_shake(source, file_name, "{}")
}

/// Trace reachability across declarations in the current package.
#[wasm_bindgen]
pub fn prpl_project_shake(source: &str, file_name: &str, files_json: &str) -> String {
    let mut parsed = parse(source, file_name);
    project::include_siblings(&mut parsed, file_name, files_json);
    if !parsed.diags.is_empty() {
        return json!({
            "exit_code": 3,
            "output": render_diags(&parsed.diags),
        })
        .to_string();
    }
    let res = shake_program(&parsed.program, false);
    let mut out = String::new();
    for item in &parsed.program.items {
        let decl = match item {
            prpl_syntax::ast::Item::FnDecl(fd) => Some((fd.name.as_str(), fd.line)),
            prpl_syntax::ast::Item::TypeDecl(td) => Some((td.name.as_str(), td.line)),
            prpl_syntax::ast::Item::EnumDecl(ed) => Some((ed.name.as_str(), ed.line)),
            prpl_syntax::ast::Item::ExternDecl(ex) => Some((ex.name.as_str(), ex.line)),
            _ => None,
        };
        if let Some((name, line)) = decl
            && res.removed.contains(name)
        {
            let _ = writeln!(out, "removed main.{name} (line {line}): nothing reaches it");
        }
    }
    let _ = writeln!(
        out,
        "kept {} declarations, removed {}",
        res.kept.len(),
        res.removed.len()
    );
    json!({
        "exit_code": 0,
        "output": out,
        "kept": res.kept.len(),
        "removed": res.removed.len(),
    })
    .to_string()
}

/// Run `prpl profile` on the Rust Tier-0 VM.
#[wasm_bindgen]
pub fn prpl_profile(source: &str, file_name: &str, files_json: &str) -> String {
    let parsed = parse(source, file_name);
    if !parsed.diags.is_empty() {
        return json!({
            "exit_code": 3,
            "output": render_diags(&parsed.diags),
        })
        .to_string();
    }
    let virtual_files = parse_string_map(files_json);
    let out = run_program(&parsed.program, &inputs::session(file_name, virtual_files));
    let tree_peak = out.peak_bytes.max(out.probe.bytes);
    let slab_peak = if tree_peak == 0 {
        0
    } else {
        tree_peak.div_ceil(65_536) * 65_536
    };
    let mut report = String::new();
    if !out.stdout.is_empty() {
        report.push_str(&out.stdout);
    }
    report.push_str("profile:\n");
    let _ = writeln!(
        report,
        "  region peak: tree backend {tree_peak} bytes, slab backend {slab_peak} bytes"
    );
    let _ = writeln!(
        report,
        "  steps: {}, spans: {}",
        out.probe.steps, out.span_count
    );
    for (name, (calls, bytes)) in &out.fn_stats {
        let _ = writeln!(report, "  fn {name}: {calls} calls, {bytes} bytes");
    }
    json!({
        "exit_code": out.exit_code,
        "output": report,
        "steps": out.probe.steps,
        "tree_peak": tree_peak,
        "slab_peak": slab_peak,
    })
    .to_string()
}

fn measured_ratio(observed: usize, total: usize) -> String {
    if total == 0 {
        return "not measured".to_owned();
    }
    #[allow(clippy::cast_precision_loss)]
    let pct = observed as f64 * 100.0 / total as f64;
    format!("{pct:.1}%")
}

fn format_test_report(rep: &prpl_test::TestSuiteReport, show_coverage: bool) -> String {
    let mut out = String::new();
    for case in &rep.cases {
        let _ = writeln!(out, "{}", case.status_line());
        if !case.stdout.is_empty() {
            let _ = writeln!(out, "{}", case.stdout.trim_end_matches('\n'));
        }
    }
    let _ = writeln!(
        out,
        "{} passed, {} failed, in both memory backends",
        rep.passed_count(),
        rep.failed_count()
    );
    let _ = writeln!(
        out,
        "tiers: unit {}, integration {}, e2e {}",
        rep.unit_count, rep.integration_count, rep.e2e_count
    );
    if show_coverage {
        let pct = measured_ratio(rep.coverage.covered_lines, rep.coverage.total_lines);
        let _ = writeln!(
            out,
            "coverage: {} of {} statements ran ({pct})",
            rep.coverage.covered_lines, rep.coverage.total_lines
        );
        for (fname, lines) in &rep.coverage.missed_by_file {
            let list = lines
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "{fname}: lines {list} never ran");
        }
    }
    out
}

/// Run `prpl test` (with optional tier filter, coverage, and multi-file `files_json`) in the browser VM.
#[cfg_attr(target_family = "wasm", wasm_bindgen)]
pub fn prpl_test_vm(
    source: &str,
    file_name: &str,
    tier: &str,
    show_coverage: bool,
    files_json: &str,
    level: Option<u8>,
) -> String {
    let tier_filter = match tier {
        "unit" => Some(TestTier::Unit),
        "integration" => Some(TestTier::Integration),
        "e2e" => Some(TestTier::E2e),
        _ => None,
    };
    let virtual_files = parse_string_map(files_json);
    let mut parsed = parse_project(source, file_name, &virtual_files);
    if parsed.diags.is_empty() {
        parsed.diags.extend(check_level_gates(
            &parsed.program,
            level.unwrap_or(2),
            file_name,
        ));
    }
    if !parsed.diags.is_empty() {
        return json!({
            "exit_code": 3,
            "output": render_diags(&parsed.diags),
            "diagnostics": parsed.diags,
        })
        .to_string();
    }
    let cfg = TestRunConfig {
        tier_filter,
        collect_coverage: show_coverage,
        source_file: Some(PathBuf::from(file_name)),
        virtual_files,
        ..TestRunConfig::default()
    };
    let mut plan = TestPlan::default();
    plan.add(file_name, &parsed.program, &cfg, None);
    let rep = plan.run(file_name, &cfg, &mut VmExecutor, true);
    test_response(file_name, &rep, show_coverage)
}

fn test_response(file_name: &str, rep: &prpl_test::TestSuiteReport, show_coverage: bool) -> String {
    if !rep.diagnostics.is_empty() {
        return json!({
            "exit_code": 3,
            "output": render_diags(&rep.diagnostics),
            "diagnostics": rep.diagnostics,
        })
        .to_string();
    }
    let expected = rep.cases.iter().map(|case| case.runs).sum::<usize>();
    let counts = prpl_constants::memory::TEST_BACKENDS.map(|name| {
        rep.executions
            .get("vm")
            .and_then(|vm| vm.get(name))
            .copied()
            .unwrap_or_default()
    });
    let (exit_code, output) = if !rep.drift.is_empty() || counts != [expected; 2] {
        let mut output = format!(cli_message!(memory_test_drift), file_name);
        for pair in &rep.drift {
            for (backend, case) in prpl_constants::memory::TEST_BACKENDS.iter().zip(pair) {
                output.push('\n');
                let _ = write!(
                    output,
                    cli_message!(memory_test_backend),
                    backend,
                    case.status_line()
                );
            }
        }
        (2, output)
    } else if expected == 0 {
        (1, format!(cli_message!(no_tests), file_name))
    } else {
        (
            i32::from(!rep.is_ok()),
            format_test_report(rep, show_coverage),
        )
    };
    json!({
        "exit_code": exit_code,
        "output": output,
        "compiler_version": env!("CARGO_PKG_VERSION"),
        "executions": rep.executions,
        "drift": rep.drift,
        "passed": rep.passed_count(),
        "failed": rep.failed_count(),
    })
    .to_string()
}

/// Run `prpl mutate` AST mutation testing in the browser VM.
#[wasm_bindgen]
pub fn prpl_mutate(source: &str, file_name: &str, files_json: &str) -> String {
    let virtual_files = parse_string_map(files_json);
    let cfg = TestRunConfig {
        source_file: Some(PathBuf::from(file_name)),
        virtual_files,
        ..TestRunConfig::default()
    };
    let rep = run_mutation_suite(file_name, source, &cfg);
    if !rep.diagnostics.is_empty() {
        return json!({
            "exit_code": 1,
            "output": render_diags(&rep.diagnostics),
        })
        .to_string();
    }
    let mut out = String::new();
    for ex in &rep.excluded {
        let _ = writeln!(
            out,
            "EXCLUDED {}:{}: {} ({})",
            ex.file, ex.line, ex.description, ex.reason
        );
    }
    for m in &rep.mutants {
        if !m.killed {
            let _ = writeln!(
                out,
                "SURVIVED {}:{}: {}, and every test still passed",
                m.file, m.line, m.description
            );
        }
    }
    let killed = rep.mutants.iter().filter(|m| m.killed).count();
    let total = rep.mutants.len();
    let pct = measured_ratio(killed, total);
    if rep.excluded.is_empty() {
        let _ = writeln!(
            out,
            "mutation score: {killed} of {total} mutants killed ({pct})"
        );
    } else {
        let _ = writeln!(
            out,
            "mutation score: {killed} of {total} mutants killed ({pct}), {} excluded with a reason",
            rep.excluded.len()
        );
    }
    json!({
        "exit_code": 0,
        "output": out,
        "killed": killed,
        "total": total,
    })
    .to_string()
}

/// Verify `prove "..." { ... }` blocks in the Browser WASM sandbox using bounded property trials.
fn is_main_decl(item: &prpl_syntax::ast::Item) -> bool {
    match item {
        prpl_syntax::ast::Item::FnDecl(f) => f.name == "main",
        prpl_syntax::ast::Item::Export { item, .. } => is_main_decl(item),
        _ => false,
    }
}

fn prove_response(exit_code: i32, output: &str, sampled_pass: usize, failed: usize) -> String {
    let evidence = if exit_code != 0 || failed > 0 {
        "FAILED"
    } else if sampled_pass > 0 {
        "BOUNDED"
    } else {
        "UNKNOWN"
    };
    json!({
        "exit_code": exit_code,
        "output": output,
        "evidence": evidence,
        "proof_kind": "bounded_sampling",
        "sampled_pass": sampled_pass,
        "proved": 0,
        "failed": failed,
    })
    .to_string()
}

/// Verify `prove` blocks inside the browser WASM sandbox using bounded trials.
#[wasm_bindgen]
pub fn prpl_prove(source: &str, file_name: &str, files_json: &str) -> String {
    let virtual_files = parse_string_map(files_json);
    let parsed = parse_project(source, file_name, &virtual_files);
    let issues = if parsed.diags.is_empty() {
        check_program_with_soundness(&parsed.program, file_name).diags
    } else {
        parsed.diags
    };
    if issues.iter().any(|d| d.severity == Severity::Error) {
        return prove_response(3, &render_diags(&issues), 0, 0);
    }
    let mut decls = Vec::new();
    let mut prove_blocks = Vec::new();
    for item in &parsed.program.items {
        match item {
            prpl_syntax::ast::Item::ProveDecl(p) => prove_blocks.push(p.clone()),
            other if is_main_decl(other) => {}
            prpl_syntax::ast::Item::TestDecl(_) | prpl_syntax::ast::Item::Stmt(_) => {}
            other => decls.push(other.clone()),
        }
    }
    if prove_blocks.is_empty() {
        return prove_response(
            0,
            "No `prove` blocks found in this file.\nTip: Open 12_prove_smt.prpl to try formal proofs.\n",
            0,
            0,
        );
    }
    let mut out = String::new();
    let mut sampled_pass = 0usize;
    let mut failed = 0usize;
    for p in &prove_blocks {
        let mut items = decls.clone();
        for s in &p.body.stmts {
            items.push(prpl_syntax::ast::Item::Stmt(s.clone()));
        }
        let prog = prpl_syntax::ast::Program { items };
        let result = bounded_trials(&prog, file_name, &virtual_files);
        if let Err(message) = result {
            failed += 1;
            let _ = writeln!(out, "FAILED {}\n  Counterexample: {message}", p.name);
            continue;
        }
        let accepted = result.unwrap_or_default();
        if accepted < 32 {
            failed += 1;
            let _ = writeln!(
                out,
                "{}",
                prpl_diag::expressions::inconclusive_trial(&p.name, accepted, 32)
            );
        } else {
            sampled_pass += 1;
            let _ = writeln!(
                out,
                "BOUNDED_PASS {} (32 bounded browser trials; formal proof NOT run; run `prpl prove` locally for full Z3 SMT)",
                p.name
            );
        }
    }
    let _ = writeln!(
        out,
        "{sampled_pass} bounded pass (0 proved), {failed} failed"
    );
    prove_response(i32::from(failed > 0), &out, sampled_pass, failed)
}

fn rejected_run(diags: &[Diagnostic]) -> String {
    json!({
        "exit_code": 3, "stdout": "", "stderr": render_diags(diags), "diagnostics": diags,
        "written_files": {}, "steps": 0, "bytes": 0, "peak_bytes": 0,
    })
    .to_string()
}

fn bounded_trials(
    prog: &prpl_syntax::ast::Program,
    file_name: &str,
    virtual_files: &BTreeMap<String, String>,
) -> Result<usize, String> {
    let mut accepted = 0;
    for trial in 1u64..=256 {
        let res = run_program(
            prog,
            &inputs::proof_session(file_name, virtual_files, trial),
        );
        if res.excluded {
            continue;
        }
        accepted += 1;
        if res.exit_code != 0 {
            let message = res.fault.map_or_else(
                || res.exit_message.unwrap_or_else(|| res.stderr.clone()),
                |f| format!("{}: {}", f.code, f.message),
            );
            return Err(message);
        }
        if accepted == 32 {
            break;
        }
    }
    Ok(accepted)
}

fn run_static_checks(prog: &prpl_syntax::ast::Program, file: &str, level: u8) -> Vec<Diagnostic> {
    let mut diags = check_program_with_soundness(prog, file).diags;
    diags.extend(check_level_gates(prog, level, file));
    let (_, sec_diags) =
        check_compliance_with_policy(prog, &ComplianceConfig::for_level(level), level, file);
    diags.extend(sec_diags);
    let mem_res = check_memory_boundaries(prog, &ClusterConfig::default(), &BTreeMap::new(), file);
    diags.extend(mem_res.diags);
    diags
}

fn render_diags(diags: &[Diagnostic]) -> String {
    let mut out = String::new();
    for d in diags {
        let _ = writeln!(out, "{d}");
    }
    out
}

fn parse_string_map(raw: &str) -> BTreeMap<String, String> {
    serde_json::from_str(raw).unwrap_or_default()
}
