//! Mutation campaign report types, kill-score calculation, and Mutastic JSON parser.

use crate::sqlite_store::{MutantRunRecord, SqliteHyperGraph};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

/// Per-crate bundled mutation outcome persisted in the hypergraph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrateMutationResult {
    /// Cargo workspace crate name.
    pub crate_name: String,
    /// Transitive closure digest from the `SQLite` hypergraph.
    pub closure_digest: String,
    /// Whether this crate was satisfied from the hypergraph cache.
    pub cached: bool,
    /// Total mutants evaluated (0 when cached or no mutable diff sites).
    pub total: usize,
    /// Killed mutants.
    pub killed: usize,
    /// Survived mutants.
    pub survived: usize,
    /// Timed-out mutants.
    pub timeout: usize,
    /// Kill score percentage (`0.0..=100.0`).
    pub score_pct: f64,
    /// Elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
}

/// Overall hypergraph bundled mutation campaign report.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MutationCampaignReport {
    /// Git base revision used to determine dirty crates.
    pub base_rev: String,
    /// Whether every dirty crate met the `>= 80%` bundled kill floor.
    pub passed: bool,
    /// Per-crate outcomes.
    pub crates: Vec<CrateMutationResult>,
    /// Total elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
}

pub(super) fn cached_crate_result(crate_name: &str, closure: String) -> CrateMutationResult {
    CrateMutationResult {
        crate_name: crate_name.to_string(),
        closure_digest: closure,
        cached: true,
        total: 0,
        killed: 0,
        survived: 0,
        timeout: 0,
        score_pct: 100.0,
        elapsed_ms: 0,
    }
}

pub(super) fn compute_score_pct(killed: usize, total: usize) -> f64 {
    if total == 0 {
        return 100.0;
    }
    let k = u32::try_from(killed).unwrap_or(u32::MAX);
    let t = u32::try_from(total).unwrap_or(u32::MAX);
    (f64::from(k) / f64::from(t)) * 100.0
}

/// Parse a persisted Mutastic JSON report and record every mutant run in `SQLite`.
pub fn parse_mutastic_report(
    store: &SqliteHyperGraph,
    report_path: &Path,
    crate_name: &str,
    closure: &str,
    compiler_digest: &str,
) -> io::Result<(usize, usize, usize, usize)> {
    let raw = std::fs::read_to_string(report_path)?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    let mut counts = (0usize, 0usize, 0usize, 0usize);

    let Some(files) = val.get("files").and_then(|f| f.as_object()) else {
        return Ok(counts);
    };
    for (file, fobj) in files {
        let Some(mutants) = fobj.get("mutants").and_then(|m| m.as_array()) else {
            continue;
        };
        for m in mutants {
            record_one_mutant(
                store,
                m,
                (crate_name, file, closure, compiler_digest),
                &mut counts,
            );
        }
    }
    Ok(counts)
}

fn record_one_mutant(
    store: &SqliteHyperGraph,
    m: &serde_json::Value,
    meta: (&str, &str, &str, &str),
    counts: &mut (usize, usize, usize, usize),
) {
    let (crate_name, file, closure, compiler_digest) = meta;
    let status_str = m
        .get("status")
        .and_then(|s| s.as_str())
        .unwrap_or("Unknown");
    if matches!(status_str, "Ignored" | "CompileError" | "NoCoverage") {
        return;
    }
    counts.0 += 1;
    let norm_status = match status_str {
        "Killed" => {
            counts.1 += 1;
            "killed"
        }
        "Timeout" => {
            counts.3 += 1;
            "timeout"
        }
        _ => {
            counts.2 += 1;
            "survived"
        }
    };
    let id = m.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");
    let mut_id = format!("{crate_name}:{file}:{id}");
    let detector = m
        .get("killedBy")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .unwrap_or("none");
    let rec = MutantRunRecord {
        mut_id: &mut_id,
        unit: crate_name,
        closure_digest: closure,
        compiler_digest,
        status: norm_status,
        killer: detector,
        total_ns: 0,
    };
    let _ = store.record_mutant_run(&rec);
}
