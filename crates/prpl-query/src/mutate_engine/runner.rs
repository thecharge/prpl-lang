//! Bundled mutation campaign runner backed by `cargo-mutastic` and `SQLite` closure caching.

use super::discover::{cached_z3_cargo_configs, changed_crates_since};
use super::report::{
    CrateMutationResult, MutationCampaignReport, cached_crate_result, compute_score_pct,
    parse_mutastic_report,
};
use crate::sqlite_store::SqliteHyperGraph;
use prpl_constants::graph::{MUTASTIC_REPORTS_REL, TOOL_CARGO_MUTASTIC};
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

struct CrateRunCtx<'a> {
    store: &'a SqliteHyperGraph,
    root: &'a Path,
    base_rev: &'a str,
    compiler_digest: &'a str,
    jobs: usize,
    min_score_pct: f64,
}

/// Run bundled-only Rust mutations on all crates changed since `base_rev`,
/// using the `SQLite` hypergraph for closure caching and per-mutant tracking.
pub fn run_bundled_mutations(
    store: &SqliteHyperGraph,
    root: &Path,
    base_rev: &str,
    compiler_digest: &str,
    jobs: usize,
    min_score_pct: f64,
) -> io::Result<MutationCampaignReport> {
    run_bundled_mutations_with_options(
        store,
        root,
        base_rev,
        compiler_digest,
        jobs,
        min_score_pct,
        false,
    )
}

/// Run bundled-only Rust mutations with optional survivor-first prioritization (`18.4`).
///
/// Prioritization reorders crates by historical survivor density only; it never waives
/// or skips any crate or mutation site (fail-closed).
pub fn run_bundled_mutations_with_options(
    store: &SqliteHyperGraph,
    root: &Path,
    base_rev: &str,
    compiler_digest: &str,
    jobs: usize,
    min_score_pct: f64,
    prioritize: bool,
) -> io::Result<MutationCampaignReport> {
    let start = Instant::now();
    let mut dirty_crates = changed_crates_since(root, base_rev)?;
    if prioritize {
        prioritize_crates_by_survivors(store, &mut dirty_crates);
    }
    let ctx = CrateRunCtx {
        store,
        root,
        base_rev,
        compiler_digest,
        jobs: jobs.max(1),
        min_score_pct,
    };
    let mut results = Vec::new();
    let mut all_passed = true;

    for crate_name in dirty_crates {
        let res = run_crate_bundle(&ctx, &crate_name)?;
        if !res.cached && res.total > 0 && res.score_pct < min_score_pct {
            all_passed = false;
        }
        results.push(res);
    }

    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let status = if all_passed { "ok" } else { "error" };
    let _ = store.record_gate_run(
        "graph-mutate",
        base_rev,
        compiler_digest,
        status,
        results.len() as u64,
        elapsed_ns,
    );

    Ok(MutationCampaignReport {
        base_rev: base_rev.to_string(),
        passed: all_passed,
        crates: results,
        elapsed_ms: elapsed_ns / 1_000_000,
    })
}

fn prioritize_crates_by_survivors(store: &SqliteHyperGraph, crates: &mut [String]) {
    let mut counts = std::collections::BTreeMap::<String, i64>::new();
    let sql = "SELECT CAST(n6.key AS TEXT), COUNT(*) \
               FROM edges e \
               JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 \
               JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a6d7574616e74' \
               JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4 \
               JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = X'7374617475733a7375727669766564' \
               JOIN incidence i6 ON i6.edge_id = e.id AND i6.position = 6 \
               JOIN nodes n6 ON n6.id = i6.node_id \
               GROUP BY n6.key";
    if let Ok(mut stmt) = store.conn().prepare(sql)
        && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
    {
        for row in rows.flatten() {
            let unit = row.0.strip_prefix("unit:").unwrap_or(&row.0).to_string();
            counts.insert(unit, row.1);
        }
    }
    crates.sort_by(|a, b| {
        let ca = counts.get(a).copied().unwrap_or(0);
        let cb = counts.get(b).copied().unwrap_or(0);
        cb.cmp(&ca).then_with(|| a.cmp(b))
    });
}

fn run_crate_bundle(ctx: &CrateRunCtx<'_>, crate_name: &str) -> io::Result<CrateMutationResult> {
    let start = Instant::now();
    let closure = ctx
        .store
        .crate_closure_digest(crate_name)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let gate_name = format!("mut_bundle:{crate_name}");
    if ctx
        .store
        .check_gate_cached(&gate_name, &closure, ctx.compiler_digest)
        .map_err(|e| io::Error::other(e.to_string()))?
        .is_some()
    {
        return Ok(cached_crate_result(crate_name, closure));
    }

    let (total, killed, survived, timeout) = exec_mutastic_crate(ctx, crate_name, &closure)?;
    let score_pct = compute_score_pct(killed, total);
    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let passed = total == 0 || score_pct >= ctx.min_score_pct;
    let _ = ctx.store.record_gate_run(
        &gate_name,
        &closure,
        ctx.compiler_digest,
        if passed { "ok" } else { "error" },
        total as u64,
        elapsed_ns,
    );

    Ok(CrateMutationResult {
        crate_name: crate_name.to_string(),
        closure_digest: closure,
        cached: false,
        total,
        killed,
        survived,
        timeout,
        score_pct,
        elapsed_ms: elapsed_ns / 1_000_000,
    })
}

fn exec_mutastic_crate(
    ctx: &CrateRunCtx<'_>,
    crate_name: &str,
    closure: &str,
) -> io::Result<(usize, usize, usize, usize)> {
    let crate_dir = format!("crates/{crate_name}");
    let report_dir = ctx.root.join(MUTASTIC_REPORTS_REL);
    std::fs::create_dir_all(&report_dir)?;
    let report_path = report_dir.join(format!("{crate_name}.json"));
    let _ = std::fs::remove_file(&report_path);
    let report_arg = format!("--report=json:{}", report_path.display());
    let since_arg = format!("--since={}", ctx.base_rev);
    let workers_arg = format!("--workers={}", ctx.jobs);

    let mut cmd = Command::new(TOOL_CARGO_MUTASTIC);
    cmd.args([
        "run",
        &crate_dir,
        &since_arg,
        &workers_arg,
        "--no-suggestions",
        &report_arg,
    ]);
    let shm = Path::new("/dev/shm");
    let shm_target = if shm.is_dir() {
        let target_dir = shm.join(format!("prpl-mut-{crate_name}"));
        let _ = std::fs::create_dir_all(&target_dir);
        cmd.env(prpl_constants::env::CARGO_TARGET_DIR, &target_dir);
        Some(target_dir)
    } else {
        None
    };
    if let Some((search_cfg, lib_cfg)) = cached_z3_cargo_configs(ctx.root) {
        cmd.args(["--", "--config", &search_cfg, "--config", &lib_cfg]);
    }
    let output = cmd.current_dir(ctx.root).output()?;
    if let Some(dir) = shm_target {
        let _ = std::fs::remove_dir_all(dir);
    }

    if report_path.is_file() {
        return parse_mutastic_report(
            ctx.store,
            &report_path,
            crate_name,
            closure,
            ctx.compiler_digest,
        );
    }
    if output.status.success() {
        return Ok((0, 0, 0, 0));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("0 mutants") || stderr.contains("No mutants") {
        return Ok((0, 0, 0, 0));
    }
    Err(io::Error::other(stderr.into_owned()))
}
