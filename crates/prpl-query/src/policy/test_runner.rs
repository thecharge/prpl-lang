//! First-class Policy Self-Test Runner (`prpl graph policy test`).
//!
//! Executes `[[test]]` blocks inside any `.toml` policy pack against isolated
//! in-memory `SQLite` hypergraphs (with all `v_*` views initialized) and temporary
//! fixture workspaces.

use super::discovery::parse_policy_pack_file;
use super::engine::PolicyEngine;
use super::evaluator::PolicyContext;
use super::evaluator_prpl::PrplPolicyRunner;
use super::schema::{PolicyDecision, PolicyPack, PolicyTestCase, PolicyVerdict};
use crate::{SqliteHyperGraph, uuid_v7};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Outcome of one `[[test]]` case inside a policy pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyTestCaseResult {
    /// Pack ID declaring the test.
    pub pack_id: String,
    /// Test case name.
    pub name: String,
    /// Target policy rule ID.
    pub policy_id: String,
    /// Whether actual verdict (and optional decision) matched expectations.
    pub passed: bool,
    /// Expected verdict.
    pub expect_verdict: PolicyVerdict,
    /// Actual verdict observed.
    pub actual_verdict: PolicyVerdict,
    /// Expected decision, if asserted.
    pub expect_decision: Option<PolicyDecision>,
    /// Actual decision observed.
    pub actual_decision: PolicyDecision,
    /// Diagnostic detail or failure reason.
    pub detail: String,
}

/// Deterministic JSON-serializable summary for `prpl graph policy test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyTestReport {
    /// `true` iff every discovered test case passed.
    pub passed: bool,
    /// Total number of test cases executed.
    pub total: usize,
    /// Number of passing test cases.
    pub passed_count: usize,
    /// Number of failing test cases.
    pub failed_count: usize,
    /// Individual test case outcomes.
    pub cases: Vec<PolicyTestCaseResult>,
}

struct TempFixtureDir(PathBuf);

impl TempFixtureDir {
    fn new(label: &str) -> Result<Self, String> {
        let base = std::env::temp_dir();
        let dir = base.join(format!("prpl_policy_test_{label}_{}", uuid_v7()));
        if let Err(e) = fs::create_dir_all(&dir) {
            let msg = format!("failed to create policy test temp dir: {e}");
            return Err(msg);
        }
        Ok(Self(dir))
    }
}

impl Drop for TempFixtureDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Run all `[[test]]` cases across a `.toml` policy pack file or directory of packs.
pub fn run_policy_tests(
    target: &Path,
    prpl_runner: Option<&dyn PrplPolicyRunner>,
) -> Result<PolicyTestReport, String> {
    let files = collect_pack_files(target)?;
    let mut cases = Vec::new();
    for file in files {
        let pack = parse_policy_pack_file(&file)?;
        if pack.test.is_empty() {
            continue;
        }
        for tc in &pack.test {
            cases.push(run_single_test_case(&pack, tc, prpl_runner));
        }
    }
    let passed_count = cases.iter().filter(|c| c.passed).count();
    let total = cases.len();
    let failed_count = total.saturating_sub(passed_count);
    Ok(PolicyTestReport {
        passed: failed_count == 0,
        total,
        passed_count,
        failed_count,
        cases,
    })
}

fn collect_pack_files(target: &Path) -> Result<Vec<PathBuf>, String> {
    if target.is_file() {
        return Ok(vec![target.to_path_buf()]);
    }
    if !target.is_dir() {
        let msg = format!("policy test target '{}' does not exist", target.display());
        return Err(msg);
    }
    let mut files = BTreeSet::new();
    let entries = match fs::read_dir(target) {
        Ok(e) => e,
        Err(e) => {
            let msg = format!("failed to read '{}': {e}", target.display());
            return Err(msg);
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("toml") {
            files.insert(path);
        }
    }
    Ok(files.into_iter().collect())
}

fn run_single_test_case(
    pack: &PolicyPack,
    tc: &PolicyTestCase,
    prpl_runner: Option<&dyn PrplPolicyRunner>,
) -> PolicyTestCaseResult {
    let store = match SqliteHyperGraph::open_in_memory() {
        Ok(s) => s,
        Err(err) => {
            return test_error_result(pack, tc, format!("in-memory hypergraph open failed: {err}"));
        }
    };
    if let Some(sql) = &tc.fixture_sql
        && let Err(err) = store.conn().execute_batch(sql)
    {
        return test_error_result(pack, tc, format!("fixture_sql failed: {err}"));
    }
    let tmp = match TempFixtureDir::new(&tc.policy_id) {
        Ok(d) => d,
        Err(err) => return test_error_result(pack, tc, err),
    };
    if let Err(err) = write_fixture_files(&tmp.0, &tc.fixture_files) {
        return test_error_result(pack, tc, err);
    }

    let mut engine = PolicyEngine::with_default_evaluators();
    if let Err(err) = engine.apply_pack(pack.clone(), false) {
        return test_error_result(pack, tc, format!("pack load failed: {err}"));
    }
    let mut ctx = PolicyContext::new(&tmp.0);
    ctx.store = Some(&store);
    ctx.metrics_override = tc.fixture_metrics.clone();
    ctx.prpl_runner = prpl_runner;

    let Some(outcome) = engine.evaluate_rule_by_id(&tc.policy_id, &ctx) else {
        return test_error_result(
            pack,
            tc,
            format!(
                "policy_id '{}' not found in pack '{}'",
                tc.policy_id, pack.pack.pack_id
            ),
        );
    };

    let verdict_ok = outcome.verdict == tc.expect_verdict;
    let decision_ok = tc
        .expect_decision
        .is_none_or(|want| outcome.decision == want);
    let passed = verdict_ok && decision_ok;
    let detail = if passed {
        outcome.summary
    } else {
        format!(
            "expected verdict={} (decision={:?}), got verdict={} (decision={}): {}",
            tc.expect_verdict.as_str(),
            tc.expect_decision.map(PolicyDecision::as_str),
            outcome.verdict.as_str(),
            outcome.decision.as_str(),
            outcome.summary
        )
    };
    PolicyTestCaseResult {
        pack_id: pack.pack.pack_id.clone(),
        name: tc.name.clone(),
        policy_id: tc.policy_id.clone(),
        passed,
        expect_verdict: tc.expect_verdict,
        actual_verdict: outcome.verdict,
        expect_decision: tc.expect_decision,
        actual_decision: outcome.decision,
        detail,
    }
}

fn write_fixture_files(
    root: &Path,
    files: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    for (rel, content) in files {
        let dest = root.join(rel);
        if let Some(parent) = dest.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            let msg = format!("failed to create dir for '{rel}': {e}");
            return Err(msg);
        }
        if let Err(e) = fs::write(&dest, content) {
            let msg = format!("failed to write fixture '{rel}': {e}");
            return Err(msg);
        }
    }
    Ok(())
}

fn test_error_result(
    pack: &PolicyPack,
    tc: &PolicyTestCase,
    detail: String,
) -> PolicyTestCaseResult {
    PolicyTestCaseResult {
        pack_id: pack.pack.pack_id.clone(),
        name: tc.name.clone(),
        policy_id: tc.policy_id.clone(),
        passed: false,
        expect_verdict: tc.expect_verdict,
        actual_verdict: PolicyVerdict::Error,
        expect_decision: tc.expect_decision,
        actual_decision: PolicyDecision::Halt,
        detail,
    }
}
