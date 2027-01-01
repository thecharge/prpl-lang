//! Bundled mutation campaign runner backed by `cargo-mutastic` and `SQLite` closure caching.

use super::discover::{cached_z3_cargo_configs, changed_crates_since};
use super::report::{
    CrateMutationResult, MutationCampaignReport, cached_crate_result, compute_score_pct,
    parse_mutastic_report,
};
use crate::sqlite_store::SqliteHyperGraph;
use prpl_constants::graph::{MUTASTIC_REPORTS_REL, TOOL_CARGO_MUTASTIC};
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

struct UncachedJob {
    slot: usize,
    crate_name: String,
    closure: String,
}

struct ExecOutcome {
    slot: usize,
    crate_name: String,
    closure: String,
    report_path: PathBuf,
    output: Output,
    elapsed_ns: u64,
}

struct WorkerEnv<'a> {
    root: &'a Path,
    base_rev: &'a str,
    total_jobs: usize,
    max_crate_workers: usize,
    active_workers: AtomicUsize,
    z3_cfgs: Option<&'a (String, String)>,
}

const MIN_SHM_FREE_KB: u64 = 10 * 1024 * 1024;

struct TempDirGuard {
    path: Option<PathBuf>,
    ephemeral: bool,
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if self.ephemeral
            && let Some(dir) = self.path.as_deref()
        {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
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

    let force_fresh = crate::sqlite_store::no_cache_env_enabled();
    let (mut slots, uncached) =
        partition_cached_crates(store, &dirty_crates, compiler_digest, force_fresh)?;
    let mut all_passed = true;
    let mut first_err: Option<io::Error> = None;
    run_uncached_parallel(
        root,
        base_rev,
        jobs.max(1),
        uncached,
        |out| match finalize_crate_outcome(store, out, compiler_digest, min_score_pct) {
            Ok(res) => {
                if !res.cached && res.total > 0 && res.score_pct < min_score_pct {
                    all_passed = false;
                }
                slots[res.slot] = Some(res.result);
            }
            Err(err) => {
                all_passed = false;
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        },
    )?;
    if let Some(err) = first_err {
        return Err(err);
    }

    let results: Vec<CrateMutationResult> = slots.into_iter().flatten().collect();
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

fn partition_cached_crates(
    store: &SqliteHyperGraph,
    dirty_crates: &[String],
    compiler_digest: &str,
    force_fresh: bool,
) -> io::Result<(Vec<Option<CrateMutationResult>>, Vec<UncachedJob>)> {
    let mut slots = vec![None; dirty_crates.len()];
    let mut uncached = Vec::new();
    for (slot, crate_name) in dirty_crates.iter().enumerate() {
        let closure = store
            .crate_closure_digest(crate_name)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let gate_name = format!("mut_bundle:{crate_name}");
        if !force_fresh
            && store
                .check_gate_cached(&gate_name, &closure, compiler_digest)
                .map_err(|e| io::Error::other(e.to_string()))?
                .is_some()
        {
            slots[slot] = Some(cached_crate_result(crate_name, closure));
        } else {
            uncached.push(UncachedJob {
                slot,
                crate_name: crate_name.clone(),
                closure,
            });
        }
    }
    Ok((slots, uncached))
}

fn read_env_worker_cap() -> Option<usize> {
    let mut cap: Option<usize> = None;
    for key in [
        prpl_constants::env::THREADS,
        prpl_constants::env::CARGO_BUILD_JOBS,
    ] {
        if let Ok(raw) = std::env::var(key)
            && let Ok(n) = raw.trim().parse::<usize>()
            && n > 0
        {
            cap = Some(cap.map_or(n, |cur| cur.min(n)));
        }
    }
    cap
}

fn cap_worker_jobs(requested_jobs: usize, env_cap: Option<usize>) -> usize {
    let base = requested_jobs.max(1);
    env_cap.map_or(base, |cap| base.min(cap.max(1)))
}

#[cfg(test)]
fn crate_worker_count(uncached_len: usize) -> usize {
    crate_worker_count_capped(uncached_len, None)
}

fn crate_worker_count_capped(uncached_len: usize, max_jobs: Option<usize>) -> usize {
    if uncached_len == 0 {
        return 0;
    }
    let nproc = std::thread::available_parallelism().map_or(4, usize::from);
    let max_concurrent = if nproc >= 4 { 2 } else { 1 };
    let cap = max_jobs.map_or(max_concurrent, |j| max_concurrent.min(j.max(1)));
    cap.min(uncached_len)
}

fn dynamic_mutastic_workers(
    total_jobs: usize,
    remaining_crates: usize,
    max_crate_workers: usize,
) -> usize {
    let effective_crates = remaining_crates.clamp(1, max_crate_workers.max(1));
    let jobs = total_jobs.max(1);
    (jobs / effective_crates).clamp(1, jobs)
}

fn shm_has_headroom(min_free_kb: u64) -> bool {
    let shm = Path::new("/dev/shm");
    if !shm.is_dir() {
        return false;
    }
    let Ok(out) = Command::new("df").args(["-Pk", "/dev/shm"]).output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .nth(1)
        .and_then(|line| line.split_whitespace().nth(3))
        .and_then(|avail| avail.parse::<u64>().ok())
        .is_some_and(|avail_kb| avail_kb >= min_free_kb)
}

fn prepare_worker_target_dir(root: &Path, worker_id: usize) -> TempDirGuard {
    let pid = std::process::id();
    if shm_has_headroom(MIN_SHM_FREE_KB) {
        let dir = Path::new("/dev/shm").join(format!("prpl-mut-worker-{pid}-{worker_id}"));
        let _ = std::fs::create_dir_all(&dir);
        return TempDirGuard {
            path: Some(dir),
            ephemeral: true,
        };
    }
    let fallback = root
        .join("target")
        .join("mutastic-workers")
        .join(format!("worker-{worker_id}"));
    let _ = std::fs::create_dir_all(&fallback);
    TempDirGuard {
        path: Some(fallback),
        ephemeral: false,
    }
}

fn run_uncached_parallel(
    root: &Path,
    base_rev: &str,
    jobs: usize,
    uncached: Vec<UncachedJob>,
    mut on_outcome: impl FnMut(ExecOutcome),
) -> io::Result<()> {
    let env_cap = read_env_worker_cap();
    let effective_jobs = cap_worker_jobs(jobs, env_cap);
    let workers = crate_worker_count_capped(uncached.len(), Some(effective_jobs));
    if workers == 0 {
        return Ok(());
    }
    let z3_cfgs = cached_z3_cargo_configs(root);
    let env = WorkerEnv {
        root,
        base_rev,
        total_jobs: effective_jobs,
        max_crate_workers: workers,
        active_workers: AtomicUsize::new(0),
        z3_cfgs: z3_cfgs.as_ref(),
    };
    let queue = Arc::new(Mutex::new(VecDeque::from(uncached)));
    let (tx, rx) = mpsc::channel::<io::Result<ExecOutcome>>();

    let mut first_err: Option<io::Error> = None;
    std::thread::scope(|s| {
        for worker_id in 0..workers {
            let q = Arc::clone(&queue);
            let tx_w = tx.clone();
            let env_ref = &env;
            s.spawn(move || run_worker_loop(worker_id, &q, &tx_w, env_ref));
        }
        drop(tx);
        for item in rx {
            match item {
                Ok(out) => on_outcome(out),
                Err(err) if first_err.is_none() => first_err = Some(err),
                Err(_) => {}
            }
        }
    });

    if let Some(err) = first_err {
        return Err(err);
    }
    Ok(())
}

fn run_worker_loop(
    worker_id: usize,
    queue: &Mutex<VecDeque<UncachedJob>>,
    tx: &mpsc::Sender<io::Result<ExecOutcome>>,
    env: &WorkerEnv<'_>,
) {
    // Reuse one isolated worker target directory across all crates in this campaign
    // so compatible Cargo dependency artifacts are reused; TempDirGuard cleans up on exit/panic.
    let target_guard = prepare_worker_target_dir(env.root, worker_id);
    loop {
        let next = queue.lock().ok().and_then(|mut q| {
            let job = q.pop_front()?;
            Some((job, q.len()))
        });
        let Some((job, queued_after)) = next else {
            break;
        };
        let active = env.active_workers.fetch_add(1, Ordering::AcqRel) + 1;
        let remaining = queued_after + active;
        let mutastic_workers =
            dynamic_mutastic_workers(env.total_jobs, remaining, env.max_crate_workers);
        let outcome = exec_mutastic_job(env, job, target_guard.path.as_deref(), mutastic_workers);
        env.active_workers.fetch_sub(1, Ordering::AcqRel);
        let _ = tx.send(outcome);
    }
}

fn exec_mutastic_job(
    env: &WorkerEnv<'_>,
    job: UncachedJob,
    target_dir: Option<&Path>,
    mutastic_workers: usize,
) -> io::Result<ExecOutcome> {
    let start = Instant::now();
    let crate_dir = format!("crates/{}", job.crate_name);
    let report_dir = env.root.join(MUTASTIC_REPORTS_REL);
    std::fs::create_dir_all(&report_dir)?;
    let report_path = report_dir.join(format!("{}.json", job.crate_name));
    let _ = std::fs::remove_file(&report_path);
    let report_arg = format!("--report=json:{}", report_path.display());
    let since_arg = format!("--since={}", env.base_rev);
    let workers_arg = format!("--workers={mutastic_workers}");

    let mut cmd = Command::new(TOOL_CARGO_MUTASTIC);
    cmd.args([
        "run",
        &crate_dir,
        &since_arg,
        &workers_arg,
        "--no-suggestions",
        &report_arg,
    ]);
    if let Some(dir) = target_dir {
        cmd.env(prpl_constants::env::CARGO_TARGET_DIR, dir);
    }
    if let Some((search_cfg, lib_cfg)) = env.z3_cfgs {
        cmd.args(["--", "--config", search_cfg, "--config", lib_cfg]);
    }
    let output = cmd.current_dir(env.root).output()?;
    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    Ok(ExecOutcome {
        slot: job.slot,
        crate_name: job.crate_name,
        closure: job.closure,
        report_path,
        output,
        elapsed_ns,
    })
}

struct FinalizedCrate {
    slot: usize,
    cached: bool,
    total: usize,
    score_pct: f64,
    result: CrateMutationResult,
}

fn finalize_crate_outcome(
    store: &SqliteHyperGraph,
    out: ExecOutcome,
    compiler_digest: &str,
    min_score_pct: f64,
) -> io::Result<FinalizedCrate> {
    let (total, killed, survived, timeout) = if out.report_path.is_file() {
        parse_mutastic_report(
            store,
            &out.report_path,
            &out.crate_name,
            &out.closure,
            compiler_digest,
        )?
    } else if out.output.status.success() {
        (0, 0, 0, 0)
    } else {
        let stderr = String::from_utf8_lossy(&out.output.stderr);
        if stderr.contains("0 mutants") || stderr.contains("No mutants") {
            (0, 0, 0, 0)
        } else {
            return Err(io::Error::other(stderr.into_owned()));
        }
    };

    let score_pct = compute_score_pct(killed, total);
    let passed = total == 0 || score_pct >= min_score_pct;
    let gate_name = format!("mut_bundle:{}", out.crate_name);
    let _ = store.record_gate_run(
        &gate_name,
        &out.closure,
        compiler_digest,
        if passed { "ok" } else { "error" },
        total as u64,
        out.elapsed_ns,
    );

    Ok(FinalizedCrate {
        slot: out.slot,
        cached: false,
        total,
        score_pct,
        result: CrateMutationResult {
            crate_name: out.crate_name,
            closure_digest: out.closure,
            cached: false,
            total,
            killed,
            survived,
            timeout,
            score_pct,
            elapsed_ms: out.elapsed_ns / 1_000_000,
        },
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

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
