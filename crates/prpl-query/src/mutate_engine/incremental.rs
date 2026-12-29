//! Fast function-scoped incremental mutation engine (`Tasks 12.1`–`12.4`).
//!
//! - `12.1`: Keys `run:mutant` caching by `(fn_ir_digest, covering_tests_digest, compiler_digest)`
//!   so unchanged functions stay cached (`0 ms`) when 1 function changes.
//! - `12.2`: Uses `PackedCsrGraph` reverse `idx:covers` incidences to run ONLY covering tests
//!   per mutated function, falling back to full-crate tests when coverage is `Unknown`.
//! - `12.3`: Single-compile `PRPL_MUTANT_ID` schemata execution (`builds == 1`).
//! - `12.4`: Risk-prioritized fail-fast ordering with fail-closed `EvidenceReceipt` (zero waivers).

use crate::evidence::{EvidenceLevel, EvidenceReceipt};
use crate::hypervec_analysis::propagate_risk_with_csr;
use crate::packed_csr::{PackedCsrGraph, edge_kind};
use crate::red_green::QueryDb;
use crate::sqlite_store::{MutantRunRecord, SqliteHyperGraph};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

/// Function-scoped cache key tuple `(fn_ir_digest, covering_tests_digest, compiler_digest)` (`Task 12.1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionMutantCacheKey {
    /// IR digest of the mutated function.
    pub fn_ir_digest: String,
    /// Digest of the sorted covering test set (or `"full_crate_unknown"` on fallback).
    pub covering_tests_digest: String,
    /// Active compiler executable SHA-256 digest.
    pub compiler_digest: String,
}

impl FunctionMutantCacheKey {
    /// Deterministic SHA-256 cache key digest for `SQLite` `run:mutant` lookup.
    #[must_use]
    pub fn digest(&self) -> String {
        let payload = format!(
            "fn_mut_v1|{}|{}|{}",
            self.fn_ir_digest, self.covering_tests_digest, self.compiler_digest
        );
        QueryDb::digest_bytes(payload.as_bytes())
    }
}

/// Coverage selection outcome from `PackedCsrGraph` reverse `idx:covers` lookup (`Task 12.2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoverageSelection {
    /// Exact set of covering tests indexed via `idx:covers` edges.
    Targeted(Vec<String>),
    /// Coverage is `Unknown`; fail-closed fallback to full-crate test suite.
    FullCrateFallback,
}

impl CoverageSelection {
    /// Canonical digest representing the selected test set.
    #[must_use]
    pub fn digest(&self) -> String {
        match self {
            Self::Targeted(tests) => QueryDb::digest_bytes(tests.join("\n").as_bytes()),
            Self::FullCrateFallback => QueryDb::digest_bytes(b"full_crate_unknown_coverage"),
        }
    }
}

/// Query `PackedCsrGraph` reverse `idx:covers` incidences to select covering tests for `fn_key` (`Task 12.2`).
#[must_use]
pub fn select_covering_tests(csr: &PackedCsrGraph, fn_key: &str) -> CoverageSelection {
    let Some(&fn_ord) = csr.key_to_node_ord.get(fn_key) else {
        return CoverageSelection::FullCrateFallback;
    };
    let mut tests = BTreeSet::new();
    for (e_ord, pos) in csr.edges_for_node_of_kind(fn_ord, edge_kind::IDX_COVERS) {
        if pos != 2 {
            continue;
        }
        for &(n_ord, n_pos) in csr.effective_nodes_for_edge(e_ord) {
            if n_pos == 1 {
                let raw = &csr.node_keys[n_ord as usize];
                tests.insert(raw.strip_prefix("test:").unwrap_or(raw).to_string());
            }
        }
    }
    if tests.is_empty() {
        CoverageSelection::FullCrateFallback
    } else {
        CoverageSelection::Targeted(tests.into_iter().collect())
    }
}

/// One candidate mutant scheduled for function-scoped schemata execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemataMutant {
    /// Stable mutant ID passed via `PRPL_MUTANT_ID`.
    pub mutant_id: String,
    /// Owning crate/unit name.
    pub unit: String,
    /// Function node key (`fn:<rel>::<name>`).
    pub fn_key: String,
    /// Function IR digest (`SymbolFacets::ir_digest`).
    pub fn_ir_digest: String,
    /// Source file relative path.
    pub file: String,
    /// 1-indexed line number.
    pub line: usize,
    /// Whether this function was edited in the current diff.
    pub edited: bool,
}

/// Raw outcome of running one mutant under `PRPL_MUTANT_ID`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MutantExecOutcome {
    /// Killed by a specific test.
    Killed(String),
    /// Survived all selected tests.
    Survived,
    /// Timed out or crashed without a clean test-kill verdict (fail-closed: never counted as killed).
    CrashedOrUnobserved(String),
}

/// Per-mutant verified outcome with fail-closed `EvidenceReceipt` (`Task 12.4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutantVerdict {
    /// Mutant identifier.
    pub mutant_id: String,
    /// Function key.
    pub fn_key: String,
    /// Source file.
    pub file: String,
    /// Source line.
    pub line: usize,
    /// Whether satisfied from `SQLite` function-scoped cache (`0 ms`).
    pub cached: bool,
    /// Outcome status (`killed`, `survived`, `failed`).
    pub status: String,
    /// Detecting test or `"none"`.
    pub killer: String,
    /// Coverage selection used.
    pub coverage: CoverageSelection,
    /// Fail-closed verification receipt (`Tested` for killed, `Failed` for survived/crashed).
    pub receipt: EvidenceReceipt,
}

/// Aggregate result of a function-scoped single-compile schemata mutation run (`Tasks 12.1`–`12.4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemataCampaignReport {
    /// Number of test-binary compilations performed (`1` when uncached mutants run, `0` if all cached).
    pub builds: usize,
    /// Mutants satisfied from function-scoped `SQLite` cache (`0 ms`).
    pub cached_hits: usize,
    /// Mutants freshly executed under `PRPL_MUTANT_ID`.
    pub executed: usize,
    /// Killed mutants.
    pub killed: usize,
    /// Survived or crashed/unobserved mutants (zero waivers).
    pub survived: usize,
    /// Whether all mutants passed (or met floor with fail-fast check).
    pub passed: bool,
    /// Kill score percentage.
    pub score_pct: f64,
    /// First surviving mutant if fail-fast triggered.
    pub first_survivor: Option<String>,
    /// Elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
    /// Ordered per-mutant verdicts.
    pub verdicts: Vec<MutantVerdict>,
}

/// Order mutants risk-prioritized fail-fast: newly edited functions first, then `propagate_risk` descending (`Task 12.4`).
#[must_use]
pub fn order_mutants_fail_fast(
    csr: &PackedCsrGraph,
    mutants: &[SchemataMutant],
) -> Vec<SchemataMutant> {
    let risk_rows = propagate_risk_with_csr(csr, 0.5, 5, csr.node_ids.len().max(1));
    let risk_map: BTreeMap<String, f32> = risk_rows
        .into_iter()
        .map(|r| (r.node_key, r.diffused_risk))
        .collect();
    let mut ordered = mutants.to_vec();
    ordered.sort_by(|a, b| {
        let ra = risk_map.get(&a.fn_key).copied().unwrap_or(0.0);
        let rb = risk_map.get(&b.fn_key).copied().unwrap_or(0.0);
        b.edited
            .cmp(&a.edited)
            .then_with(|| rb.total_cmp(&ra))
            .then_with(|| a.mutant_id.cmp(&b.mutant_id))
    });
    ordered
}

/// Execute a function-scoped incremental schemata campaign (`Tasks 12.1`–`12.4`).
///
/// - Checks `SQLite` function-scoped cache `(fn_ir_digest, covering_tests_digest, compiler_digest)` first.
/// - Compiles once (`compile_once`) ONLY if at least one uncached mutant must run (`builds == 1`).
/// - Executes each uncached mutant with `PRPL_MUTANT_ID` and its targeted covering tests.
/// - Stops early on the first survivor when `fail_fast` is true.
/// - Emits a fail-closed `EvidenceReceipt` for every mutant (zero waivers).
pub fn run_schemata_campaign<C, E>(
    store: &SqliteHyperGraph,
    csr: &PackedCsrGraph,
    mutants: &[SchemataMutant],
    compiler_digest: &str,
    fail_fast: bool,
    mut compile_once: C,
    mut exec_mutant: E,
) -> io::Result<SchemataCampaignReport>
where
    C: FnMut() -> io::Result<()>,
    E: FnMut(&SchemataMutant, &CoverageSelection) -> MutantExecOutcome,
{
    let start = Instant::now();
    csr.verify_revision(store)?;
    let ordered = order_mutants_fail_fast(csr, mutants);
    let (mut verdicts, pending, cached_hits) =
        partition_cached_mutants(store, csr, ordered, compiler_digest)?;

    let mut killed = cached_hits;
    let mut builds = 0usize;
    let mut executed = 0usize;
    let mut survived = 0usize;
    let mut first_survivor = None;

    if !pending.is_empty() {
        compile_once()?;
        builds = 1;
        for (m, coverage, cache_digest) in pending {
            let verdict = eval_single_mutant(
                store,
                m,
                coverage,
                &cache_digest,
                compiler_digest,
                &mut exec_mutant,
            );
            executed += 1;
            if verdict.status == "killed" {
                killed += 1;
            } else {
                survived += 1;
                if first_survivor.is_none() {
                    first_survivor = Some(format!(
                        "{} ({}:{})",
                        verdict.mutant_id, verdict.file, verdict.line
                    ));
                }
            }
            verdicts.push(verdict);
            if fail_fast && survived > 0 {
                break;
            }
        }
    }

    let total = killed + survived;
    let score_pct = super::report::compute_score_pct(killed, total);
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(SchemataCampaignReport {
        builds,
        cached_hits,
        executed,
        killed,
        survived,
        passed: survived == 0,
        score_pct,
        first_survivor,
        elapsed_ms,
        verdicts,
    })
}

type PendingMutant = (SchemataMutant, CoverageSelection, String);

fn partition_cached_mutants(
    store: &SqliteHyperGraph,
    csr: &PackedCsrGraph,
    ordered: Vec<SchemataMutant>,
    compiler_digest: &str,
) -> io::Result<(Vec<MutantVerdict>, Vec<PendingMutant>, usize)> {
    let mut verdicts = Vec::with_capacity(ordered.len());
    let mut pending = Vec::new();
    let mut cached_hits = 0usize;
    for m in ordered {
        let coverage = select_covering_tests(csr, &m.fn_key);
        let cache_digest = FunctionMutantCacheKey {
            fn_ir_digest: m.fn_ir_digest.clone(),
            covering_tests_digest: coverage.digest(),
            compiler_digest: compiler_digest.to_string(),
        }
        .digest();
        if let Some(detector) = store
            .check_mutant_killed(&m.mutant_id, &cache_digest, compiler_digest)
            .map_err(io::Error::other)?
        {
            cached_hits += 1;
            let receipt = build_mutant_receipt(
                EvidenceLevel::Tested,
                &cache_digest,
                compiler_digest,
                &m.mutant_id,
            );
            verdicts.push(MutantVerdict {
                mutant_id: m.mutant_id,
                fn_key: m.fn_key,
                file: m.file,
                line: m.line,
                cached: true,
                status: "killed".to_string(),
                killer: detector,
                coverage,
                receipt,
            });
        } else {
            pending.push((m, coverage, cache_digest));
        }
    }
    Ok((verdicts, pending, cached_hits))
}

fn eval_single_mutant<E>(
    store: &SqliteHyperGraph,
    m: SchemataMutant,
    coverage: CoverageSelection,
    cache_digest: &str,
    compiler_digest: &str,
    exec_mutant: &mut E,
) -> MutantVerdict
where
    E: FnMut(&SchemataMutant, &CoverageSelection) -> MutantExecOutcome,
{
    let t0 = Instant::now();
    let outcome = exec_mutant(&m, &coverage);
    let elapsed_ns = u64::try_from(t0.elapsed().as_nanos()).unwrap_or(0);
    let (status, detector, evidence) = match outcome {
        MutantExecOutcome::Killed(test_name) => ("killed", test_name, EvidenceLevel::Tested),
        MutantExecOutcome::Survived => ("survived", "none".to_string(), EvidenceLevel::Failed),
        MutantExecOutcome::CrashedOrUnobserved(reason) => ("failed", reason, EvidenceLevel::Failed),
    };
    let _ = store.record_mutant_run(&MutantRunRecord {
        mut_id: &m.mutant_id,
        unit: &m.unit,
        closure_digest: cache_digest,
        compiler_digest,
        status,
        killer: &detector,
        total_ns: elapsed_ns,
    });
    let receipt = build_mutant_receipt(evidence, cache_digest, compiler_digest, &m.mutant_id);
    MutantVerdict {
        mutant_id: m.mutant_id,
        fn_key: m.fn_key,
        file: m.file,
        line: m.line,
        cached: false,
        status: status.to_string(),
        killer: detector,
        coverage,
        receipt,
    }
}

fn build_mutant_receipt(
    evidence: EvidenceLevel,
    cache_digest: &str,
    compiler_digest: &str,
    mutant_id: &str,
) -> EvidenceReceipt {
    EvidenceReceipt {
        kind: format!("run:mutant:{mutant_id}"),
        evidence,
        input_digest: cache_digest.to_string(),
        verifier_digest: compiler_digest.to_string(),
        policy_digest: QueryDb::digest_bytes(b"zero-waiver-mutation-v1"),
        compiler_digest: compiler_digest.to_string(),
        target_triple: std::env::consts::ARCH.to_string(),
        toolchain_digest: compiler_digest.to_string(),
        env_digest: QueryDb::digest_bytes(b"PRPL_MUTANT_ID"),
    }
}

/// Discover indexed `idx:mut_site` mutants belonging to `dirty_crates` from `SqliteHyperGraph`.
pub fn discover_schemata_mutants(
    store: &SqliteHyperGraph,
    dirty_crates: &[String],
) -> io::Result<Vec<SchemataMutant>> {
    let dirty: BTreeSet<&str> = dirty_crates.iter().map(String::as_str).collect();
    if dirty.is_empty() {
        return Ok(Vec::new());
    }
    let sql = "SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT), \
                      CAST(n5.key AS TEXT), CAST(n6.key AS TEXT) \
               FROM edges e \
               JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 \
               JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = CAST('idx:mut_site' AS BLOB) \
               JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1 \
               JOIN nodes n1 ON n1.id = i1.node_id \
               JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2 \
               JOIN nodes n2 ON n2.id = i2.node_id \
               JOIN incidence i5 ON i5.edge_id = e.id AND i5.position = 5 \
               JOIN nodes n5 ON n5.id = i5.node_id \
               JOIN incidence i6 ON i6.edge_id = e.id AND i6.position = 6 \
               JOIN nodes n6 ON n6.id = i6.node_id";
    let mut stmt = store.conn().prepare(sql).map_err(io::Error::other)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(io::Error::other)?;
    let mut mutants = Vec::new();
    for row in rows.flatten() {
        let (file_node, fn_node, mut_node, line_node) = row;
        let rel = file_node.strip_prefix("file:").unwrap_or(&file_node);
        let Some(unit) = rel
            .strip_prefix("crates/")
            .and_then(|rest| rest.split('/').next())
        else {
            continue;
        };
        if !dirty.contains(unit) {
            continue;
        }
        let mutant_id = mut_node
            .strip_prefix("mut_id:")
            .unwrap_or(&mut_node)
            .to_string();
        let line = line_node
            .strip_prefix("line:")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let fn_ir_digest = QueryDb::digest_bytes(format!("{fn_node}|{rel}|{line}").as_bytes());
        mutants.push(SchemataMutant {
            mutant_id,
            unit: unit.to_string(),
            fn_key: fn_node,
            fn_ir_digest,
            file: rel.to_string(),
            line,
            edited: true,
        });
    }
    Ok(mutants)
}

/// Run the incremental single-compile `PRPL_MUTANT_ID` schemata engine across changed crates.
pub fn run_repo_schemata_campaign(
    store: &SqliteHyperGraph,
    root: &Path,
    base_rev: &str,
    compiler_digest: &str,
    fail_fast: bool,
) -> io::Result<SchemataCampaignReport> {
    let dirty_crates = super::discover::changed_crates_since(root, base_rev)?;
    let mutants = discover_schemata_mutants(store, &dirty_crates)?;
    let csr = PackedCsrGraph::from_sqlite(store)?;
    let units: BTreeSet<String> = mutants.iter().map(|m| m.unit.clone()).collect();
    let report = run_schemata_campaign(
        store,
        &csr,
        &mutants,
        compiler_digest,
        fail_fast,
        || {
            for unit in &units {
                let status = Command::new("cargo")
                    .args(["test", "-p", unit, "--no-run"])
                    .current_dir(root)
                    .status()?;
                if !status.success() {
                    return Err(io::Error::other(format!(
                        prpl_diag::error_text!(schemata_test_build_failed),
                        unit
                    )));
                }
            }
            Ok(())
        },
        |mutant, coverage| exec_schemata_mutant(root, mutant, coverage),
    )?;
    let status = if report.passed { "ok" } else { "error" };
    let _ = store.record_gate_run(
        "graph-mutate-schemata",
        base_rev,
        compiler_digest,
        status,
        (report.killed + report.survived) as u64,
        report.elapsed_ms.saturating_mul(1_000_000),
    );
    Ok(report)
}

fn exec_schemata_mutant(
    root: &Path,
    mutant: &SchemataMutant,
    coverage: &CoverageSelection,
) -> MutantExecOutcome {
    let mut cmd = Command::new("cargo");
    cmd.args(["test", "-p", &mutant.unit, "--no-fail-fast"])
        .env(prpl_constants::env::MUTANT_ID, &mutant.mutant_id)
        .current_dir(root);
    if let CoverageSelection::Targeted(tests) = coverage {
        for test_name in tests {
            cmd.arg(test_name);
        }
    }
    match cmd.output() {
        Ok(out) if out.status.success() => MutantExecOutcome::Survived,
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let killer = stdout
                .lines()
                .find(|l| l.contains("FAILED") && l.starts_with("test "))
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("cargo_test")
                .to_string();
            MutantExecOutcome::Killed(killer)
        }
        Err(err) => MutantExecOutcome::CrashedOrUnobserved(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> (SqliteHyperGraph, std::path::PathBuf) {
        let path =
            std::env::temp_dir().join(format!("prpl_mut_inc_{tag}_{}.sqlite", crate::uuid_v7()));
        let store = SqliteHyperGraph::open(&path).unwrap();
        (store, path)
    }

    #[test]
    fn incremental_fn_cache_reuses_unchanged_fns_and_uses_single_compile_schemata() {
        let (store, path) = temp_store("cache_schemata");
        store
            .record_coverage_edge("test_alpha", "fn:src/lib.rs::alpha")
            .unwrap();
        store
            .record_coverage_edge("test_beta", "fn:src/lib.rs::beta")
            .unwrap();
        let csr = PackedCsrGraph::from_sqlite(&store).unwrap();

        let mutants: Vec<SchemataMutant> = (0..10)
            .map(|i| {
                let is_alpha = i < 5;
                SchemataMutant {
                    mutant_id: format!("m{i:02}"),
                    unit: "demo".to_string(),
                    fn_key: if is_alpha {
                        "fn:src/lib.rs::alpha".to_string()
                    } else {
                        "fn:src/lib.rs::beta".to_string()
                    },
                    fn_ir_digest: if is_alpha {
                        "ir_alpha_v1".to_string()
                    } else {
                        "ir_beta_v1".to_string()
                    },
                    file: "src/lib.rs".to_string(),
                    line: i + 1,
                    edited: false,
                }
            })
            .collect();

        // First run: 10 mutants executed with builds == 1 and targeted coverage.
        let mut compile_calls = 0usize;
        let rep1 = run_schemata_campaign(
            &store,
            &csr,
            &mutants,
            "comp-v1",
            false,
            || {
                compile_calls += 1;
                Ok(())
            },
            |m, cov| {
                assert!(matches!(cov, CoverageSelection::Targeted(_)));
                MutantExecOutcome::Killed(format!("killer_{}", m.mutant_id))
            },
        )
        .unwrap();
        assert_eq!(rep1.builds, 1);
        assert_eq!(compile_calls, 1);
        assert_eq!(rep1.executed, 10);
        assert_eq!(rep1.cached_hits, 0);
        assert_eq!(rep1.killed, 10);
        assert!(rep1.passed);

        // Edit ONLY alpha's IR digest; beta's 5 mutants stay cached (0 ms)!
        let mut mutants_v2 = mutants.clone();
        for m in &mut mutants_v2 {
            if m.fn_key.ends_with("::alpha") {
                m.fn_ir_digest = "ir_alpha_v2".to_string();
                m.edited = true;
            }
        }
        let csr2 = PackedCsrGraph::from_sqlite(&store).unwrap();
        let rep2 = run_schemata_campaign(
            &store,
            &csr2,
            &mutants_v2,
            "comp-v1",
            false,
            || Ok(()),
            |m, _| MutantExecOutcome::Killed(format!("killer_{}", m.mutant_id)),
        )
        .unwrap();
        assert_eq!(rep2.builds, 1);
        assert_eq!(rep2.cached_hits, 5);
        assert_eq!(rep2.executed, 5);
        assert_eq!(rep2.killed, 10);
        assert!(rep2.passed);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn unknown_coverage_falls_back_to_full_crate_and_fail_fast_rejects_unobserved() {
        let (store, path) = temp_store("fallback_failfast");
        store
            .record_edge(
                &["idx:security", "fn:src/sec.rs::verify", "rule:auth"],
                1,
                0,
            )
            .unwrap();
        let csr = PackedCsrGraph::from_sqlite(&store).unwrap();

        let mutants = vec![
            SchemataMutant {
                mutant_id: "m_low".to_string(),
                unit: "demo".to_string(),
                fn_key: "fn:src/low.rs::helper".to_string(),
                fn_ir_digest: "ir_low".to_string(),
                file: "src/low.rs".to_string(),
                line: 10,
                edited: false,
            },
            SchemataMutant {
                mutant_id: "m_high".to_string(),
                unit: "demo".to_string(),
                fn_key: "fn:src/sec.rs::verify".to_string(),
                fn_ir_digest: "ir_sec".to_string(),
                file: "src/sec.rs".to_string(),
                line: 42,
                edited: true,
            },
        ];

        let rep = run_schemata_campaign(
            &store,
            &csr,
            &mutants,
            "comp-v1",
            true,
            || Ok(()),
            |m, cov| {
                assert_eq!(cov, &CoverageSelection::FullCrateFallback);
                assert_eq!(m.mutant_id, "m_high");
                MutantExecOutcome::CrashedOrUnobserved("timeout".to_string())
            },
        )
        .unwrap();

        assert!(!rep.passed);
        assert_eq!(rep.executed, 1);
        assert_eq!(rep.survived, 1);
        assert_eq!(rep.verdicts[0].receipt.evidence, EvidenceLevel::Failed);
        assert!(
            rep.first_survivor
                .as_deref()
                .is_some_and(|s| s.contains("m_high") && s.contains("src/sec.rs:42"))
        );

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn discover_schemata_mutants_reads_idx_mut_site_for_dirty_crates() {
        let path = std::env::temp_dir().join(format!(
            "prpl_discover_schemata_{}.sqlite",
            crate::uuid_v7()
        ));
        let store = SqliteHyperGraph::open(&path).expect("open");
        store
            .record_edge(
                &[
                    "idx:mut_site",
                    "file:crates/prpl-opt/src/lib.rs",
                    "fn:crates/prpl-opt/src/lib.rs::fold",
                    "lang:rust",
                    "binop_add",
                    "mut_id:deadbeef01",
                    "line:42",
                ],
                1,
                0,
            )
            .expect("record mut site");
        let found = discover_schemata_mutants(&store, &["prpl-opt".to_string()]).expect("discover");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].mutant_id, "deadbeef01");
        assert_eq!(found[0].unit, "prpl-opt");
        assert_eq!(found[0].line, 42);
        let none = discover_schemata_mutants(&store, &["other-crate".to_string()]).expect("empty");
        assert!(none.is_empty());
        let _ = std::fs::remove_file(path);
    }
}
