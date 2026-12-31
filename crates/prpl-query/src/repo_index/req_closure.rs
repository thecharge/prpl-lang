//! Requirements-Directed Closure Gate (`gate_requirement_closure`, Gate #9, Task 3.11).
//!
//! Parses `# prpl-req-contract` blocks in `openspec/specs/*/spec.md` into `idx:req_inv` and
//! `idx:req_own` edges, indexes `@req`/`@inv`/`@polarity` test annotations into `idx:inv_test`,
//! records `run:req_closure` evidence edges, and fails closed on touched requirements lacking:
//! 1. Positive + negative invariant tests (`req_closure_missing_polarity`)
//! 2. 8-backend semantic parity (`req_closure_backend_parity`)
//! 3. Adversarial / OOM / concurrency controls (`req_closure_missing_controls`)
//! 4. `>= 80%` mutation kill score (`req_closure_mutation_score`)

use super::{GateViolation, err_io};
use crate::graph::HyperGraph;
use crate::sqlite_store::{QueryFactory, SqliteHyperGraph};
use prpl_constants::graph::{
    DEFAULT_MIN_MUTATION_SCORE, EDGE_IDX_INV_TEST, EDGE_IDX_REQ_INV, EDGE_IDX_REQ_OWN,
    EDGE_RUN_REQ_CLOSURE, REQ_CONTRACT_MARKER, REQ_REQUIRED_BACKENDS, REQ_REQUIRED_CONTROLS,
};
use rusqlite::params;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

/// Parsed `# prpl-req-contract` block from an `openspec/specs/*/spec.md` specification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReqContract {
    /// Requirement identifier (e.g. `REQ-001`).
    pub req_id: String,
    /// Invariant identifiers required by this contract.
    pub invariants: Vec<String>,
    /// Owned repo-relative path prefixes covered by this requirement.
    pub owners: Vec<String>,
}

/// Parse all `# prpl-req-contract` blocks from a markdown specification file.
#[must_use]
pub fn parse_req_contracts(source: &str) -> Vec<ReqContract> {
    let mut out = Vec::new();
    let mut active: Option<ReqContract> = None;

    for raw_line in source.lines() {
        let line = raw_line.trim();
        if line.starts_with(REQ_CONTRACT_MARKER) {
            flush_contract(&mut active, &mut out);
            active = Some(ReqContract::default());
            continue;
        }
        let Some(contract) = active.as_mut() else {
            continue;
        };
        if line.is_empty() || line.starts_with("```") || line.starts_with("## ") {
            flush_contract(&mut active, &mut out);
            continue;
        }
        apply_contract_line(contract, line);
    }
    flush_contract(&mut active, &mut out);
    out
}

fn flush_contract(active: &mut Option<ReqContract>, out: &mut Vec<ReqContract>) {
    if let Some(c) = active.take()
        && !c.req_id.is_empty()
    {
        out.push(c);
    }
}

fn apply_contract_line(contract: &mut ReqContract, line: &str) {
    let cleaned = line.trim_start_matches('#').trim_start_matches('-').trim();
    let Some((key, val)) = cleaned.split_once(':') else {
        return;
    };
    let key = key.trim().to_ascii_lowercase();
    let val = val.trim();
    if val.is_empty() {
        return;
    }
    match key.as_str() {
        "req" | "requirement" => contract.req_id = val.to_string(),
        "inv" | "invariant" | "invariants" => {
            for item in val.split(',') {
                let id = item.trim();
                if !id.is_empty() {
                    contract.invariants.push(id.to_string());
                }
            }
        }
        "own" | "owner" | "owners" => {
            for item in val.split(',') {
                let path = item.trim();
                if !path.is_empty() {
                    contract.owners.push(path.to_string());
                }
            }
        }
        _ => {}
    }
}

/// Index all `# prpl-req-contract` blocks under `openspec/specs/*/spec.md` into `idx:req_inv`
/// and `idx:req_own` hyperedges.
pub(super) fn index_req_contracts(
    store: &mut SqliteHyperGraph,
    root: &Path,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    store
        .delete_edges_by_kind(EDGE_IDX_REQ_INV)
        .map_err(err_io)?;
    store
        .delete_edges_by_kind(EDGE_IDX_REQ_OWN)
        .map_err(err_io)?;
    let specs_dir = root.join("openspec").join("specs");
    if !specs_dir.is_dir() {
        return Ok(());
    }
    let Ok(entries) = std::fs::read_dir(&specs_dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let spec_path = entry.path().join("spec.md");
        if !spec_path.is_file() {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&spec_path) else {
            continue;
        };
        let rel = spec_path
            .strip_prefix(root)
            .unwrap_or(&spec_path)
            .to_string_lossy()
            .replace('\\', "/");
        emit_contract_edges(batch, &format!("file:{rel}"), &content);
    }
    Ok(())
}

/// Emit `idx:req_inv` and `idx:req_own` edges for contracts parsed from `content`.
pub fn emit_contract_edges(batch: &mut HyperGraph, file_key: &str, content: &str) {
    for contract in parse_req_contracts(content) {
        let req_node = format!("req:{}", contract.req_id);
        for inv in &contract.invariants {
            batch.add_edge(
                &[EDGE_IDX_REQ_INV, file_key, &req_node, &format!("inv:{inv}")],
                1,
                0,
            );
        }
        for own in &contract.owners {
            batch.add_edge(
                &[EDGE_IDX_REQ_OWN, file_key, &req_node, &format!("own:{own}")],
                1,
                0,
            );
        }
    }
}

/// Scan a source/test file for `@req <ID> @inv <INV> @polarity <POL>` annotations and emit
/// `idx:inv_test` hyperedges.
pub fn index_test_annotations(batch: &mut HyperGraph, file_key: &str, bytes: &[u8]) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    if !text.contains("@req") {
        return;
    }
    for line in text.lines() {
        if let Some((req, inv, pol)) = parse_annotation_line(line) {
            batch.add_edge(
                &[
                    EDGE_IDX_INV_TEST,
                    file_key,
                    &format!("req:{req}"),
                    &format!("inv:{inv}"),
                    &format!("polarity:{pol}"),
                ],
                1,
                0,
            );
        }
    }
}

fn parse_annotation_line(line: &str) -> Option<(String, String, String)> {
    let mut req = None;
    let mut inv = None;
    let mut pol = None;
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut i = 0usize;
    while i + 1 < tokens.len() {
        match tokens[i] {
            "@req" => {
                req = Some(
                    tokens[i + 1]
                        .trim_matches(|c| c == ',' || c == ';')
                        .to_string(),
                );
                i += 2;
            }
            "@inv" => {
                inv = Some(
                    tokens[i + 1]
                        .trim_matches(|c| c == ',' || c == ';')
                        .to_string(),
                );
                i += 2;
            }
            "@polarity" => {
                pol = Some(
                    tokens[i + 1]
                        .trim_matches(|c| c == ',' || c == ';')
                        .to_ascii_lowercase(),
                );
                i += 2;
            }
            _ => i += 1,
        }
    }
    Some((req?, inv?, pol?))
}

/// Record a requirements closure verification run (`run:req_closure`) into `store`.
pub fn record_req_closure_run(
    store: &SqliteHyperGraph,
    req_id: &str,
    verified_backends: usize,
    controls: &[&str],
    mutation_score_pct: u64,
    elapsed_ns: u64,
) -> io::Result<String> {
    let controls_csv = controls.join(",");
    store
        .record_edge(
            &[
                EDGE_RUN_REQ_CLOSURE,
                &format!("req:{req_id}"),
                &format!("backends:{verified_backends}"),
                &format!("controls:{controls_csv}"),
                &format!("mutation_pct:{mutation_score_pct}"),
            ],
            1,
            elapsed_ns,
        )
        .map_err(err_io)
}

#[derive(Default)]
struct ClosureEvidence {
    backends: usize,
    controls: BTreeSet<String>,
    mutation_pct: u64,
}

/// Gate #9: fail closed on touched requirements lacking positive+negative tests, 8-backend
/// parity, adversarial/OOM/concurrency controls, or `>= 80%` mutation kill score.
pub fn gate_requirement_closure(
    store: &SqliteHyperGraph,
    touched_paths: Option<&[String]>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let req_invs = load_req_invariants(store)?;
    if req_invs.is_empty() {
        return Ok(());
    }
    let req_owns = load_req_owners(store)?;
    let inv_tests = load_inv_tests(store)?;
    let closure_runs = load_req_closure_runs(store)?;

    for (req_id, invs) in &req_invs {
        if !is_requirement_touched(req_id, &req_owns, touched_paths) {
            continue;
        }
        check_polarity_obligation(req_id, invs, &inv_tests, violations);
        let ev = closure_runs.get(req_id);
        check_backend_parity_obligation(req_id, ev, violations);
        check_controls_obligation(req_id, invs, &inv_tests, ev, violations);
        check_mutation_obligation(req_id, ev, violations);
    }
    Ok(())
}

fn is_requirement_touched(
    req_id: &str,
    req_owns: &BTreeMap<String, Vec<String>>,
    touched_paths: Option<&[String]>,
) -> bool {
    let Some(paths) = touched_paths else {
        return true;
    };
    let Some(owners) = req_owns.get(req_id) else {
        return false;
    };
    paths.iter().any(|p| {
        owners
            .iter()
            .any(|own| p == own || p.starts_with(own) || own.starts_with(p))
    })
}

fn check_polarity_obligation(
    req_id: &str,
    invs: &BTreeSet<String>,
    inv_tests: &BTreeMap<(String, String), BTreeSet<String>>,
    violations: &mut Vec<GateViolation>,
) {
    for inv in invs {
        let pols = inv_tests.get(&(req_id.to_string(), inv.clone()));
        let has_pos = pols.is_some_and(|s| s.contains("positive"));
        let has_neg = pols.is_some_and(|s| s.contains("negative"));
        if !has_pos || !has_neg {
            violations.push(GateViolation {
                rule: "req_closure_missing_polarity".to_string(),
                subject: format!("{req_id}::{inv}"),
                detail: format!(
                    "invariant requires both positive and negative tests (positive={has_pos}, negative={has_neg})"
                ),
            });
        }
    }
}

fn check_backend_parity_obligation(
    req_id: &str,
    ev: Option<&ClosureEvidence>,
    violations: &mut Vec<GateViolation>,
) {
    let count = ev.map_or(0, |e| e.backends);
    if count < REQ_REQUIRED_BACKENDS {
        violations.push(GateViolation {
            rule: "req_closure_backend_parity".to_string(),
            subject: req_id.to_string(),
            detail: format!("verified backends {count} < required {REQ_REQUIRED_BACKENDS}"),
        });
    }
}

fn check_controls_obligation(
    req_id: &str,
    invs: &BTreeSet<String>,
    inv_tests: &BTreeMap<(String, String), BTreeSet<String>>,
    ev: Option<&ClosureEvidence>,
    violations: &mut Vec<GateViolation>,
) {
    let mut covered = ev.map_or_else(BTreeSet::new, |e| e.controls.clone());
    for inv in invs {
        if let Some(pols) = inv_tests.get(&(req_id.to_string(), inv.clone())) {
            for p in pols {
                covered.insert(p.clone());
            }
        }
    }
    let missing: Vec<&str> = REQ_REQUIRED_CONTROLS
        .iter()
        .copied()
        .filter(|ctrl| !covered.contains(*ctrl))
        .collect();
    if !missing.is_empty() {
        violations.push(GateViolation {
            rule: "req_closure_missing_controls".to_string(),
            subject: req_id.to_string(),
            detail: format!("missing required safety controls: {}", missing.join(", ")),
        });
    }
}

fn check_mutation_obligation(
    req_id: &str,
    ev: Option<&ClosureEvidence>,
    violations: &mut Vec<GateViolation>,
) {
    let pct = ev.map_or(0, |e| e.mutation_pct);
    #[allow(clippy::cast_precision_loss)]
    if (pct as f64) < DEFAULT_MIN_MUTATION_SCORE {
        violations.push(GateViolation {
            rule: "req_closure_mutation_score".to_string(),
            subject: req_id.to_string(),
            detail: format!(
                "mutation kill score {pct}% < required {DEFAULT_MIN_MUTATION_SCORE:.0}%"
            ),
        });
    }
}

fn load_req_invariants(store: &SqliteHyperGraph) -> io::Result<BTreeMap<String, BTreeSet<String>>> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_THREE_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(params![EDGE_IDX_REQ_INV.as_bytes()], |r| {
            Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })
        .map_err(err_io)?;
    let mut out = BTreeMap::<String, BTreeSet<String>>::new();
    for row in rows {
        let (req_node, inv_node) = row.map_err(err_io)?;
        let req = req_node
            .strip_prefix("req:")
            .unwrap_or(&req_node)
            .to_string();
        let inv = inv_node
            .strip_prefix("inv:")
            .unwrap_or(&inv_node)
            .to_string();
        out.entry(req).or_default().insert(inv);
    }
    Ok(out)
}

fn load_req_owners(store: &SqliteHyperGraph) -> io::Result<BTreeMap<String, Vec<String>>> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_THREE_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(params![EDGE_IDX_REQ_OWN.as_bytes()], |r| {
            Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })
        .map_err(err_io)?;
    let mut out = BTreeMap::<String, Vec<String>>::new();
    for row in rows {
        let (req_node, own_node) = row.map_err(err_io)?;
        let req = req_node
            .strip_prefix("req:")
            .unwrap_or(&req_node)
            .to_string();
        let own = own_node
            .strip_prefix("own:")
            .unwrap_or(&own_node)
            .to_string();
        out.entry(req).or_default().push(own);
    }
    Ok(out)
}

fn load_inv_tests(
    store: &SqliteHyperGraph,
) -> io::Result<BTreeMap<(String, String), BTreeSet<String>>> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_FOUR_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(params![EDGE_IDX_INV_TEST.as_bytes()], |r| {
            Ok((
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(err_io)?;
    let mut out = BTreeMap::<(String, String), BTreeSet<String>>::new();
    for row in rows {
        let (req_node, inv_node, pol_node) = row.map_err(err_io)?;
        let req = req_node
            .strip_prefix("req:")
            .unwrap_or(&req_node)
            .to_string();
        let inv = inv_node
            .strip_prefix("inv:")
            .unwrap_or(&inv_node)
            .to_string();
        let pol = pol_node
            .strip_prefix("polarity:")
            .unwrap_or(&pol_node)
            .to_ascii_lowercase();
        out.entry((req, inv)).or_default().insert(pol);
    }
    Ok(out)
}

fn load_req_closure_runs(
    store: &SqliteHyperGraph,
) -> io::Result<BTreeMap<String, ClosureEvidence>> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_FOUR_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(params![EDGE_RUN_REQ_CLOSURE.as_bytes()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(err_io)?;
    let mut out = BTreeMap::<String, ClosureEvidence>::new();
    for row in rows {
        let (req_node, bk_node, ctrl_node, mut_node) = row.map_err(err_io)?;
        let req = req_node
            .strip_prefix("req:")
            .unwrap_or(&req_node)
            .to_string();
        let backends = bk_node
            .strip_prefix("backends:")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let mut_pct = mut_node
            .strip_prefix("mutation_pct:")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let entry = out.entry(req).or_default();
        entry.backends = entry.backends.max(backends);
        entry.mutation_pct = entry.mutation_pct.max(mut_pct);
        if let Some(csv) = ctrl_node.strip_prefix("controls:") {
            for c in csv.split(',') {
                let t = c.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    entry.controls.insert(t);
                }
            }
        }
    }
    Ok(out)
}
