//! `prpl graph` subcommand: embedded `SQLite` 3-table `UUIDv7` hypergraph CLI.
//!
//! Replaces external Python hypergraph, stage-cache, standards, and mutation scripts
//! with native Rust execution backed directly by `prpl_query::SqliteHyperGraph`.

use prpl_diag::cli_message;
use prpl_query::mutate_engine::{resolve_base_rev, run_bundled_mutations};
use prpl_query::repo_index::{index_repo, run_quality_gates};
use prpl_query::{SqliteHyperGraph, current_exe_sha256, default_repo_hypergraph_path};
use std::path::{Path, PathBuf};

struct GraphOpts {
    db_path: PathBuf,
    base_rev: Option<String>,
    jobs: usize,
    min_score: f64,
    json: bool,
    positional: Vec<String>,
}

/// Entry point for `prpl graph <subcommand>`.
pub fn cmd_graph(args: &[String]) -> u8 {
    let Some((sub, rest)) = args.split_first() else {
        eprintln!(cli_message!(graph_usage));
        return 3;
    };
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let opts = parse_opts(&root, rest);
    match sub.as_str() {
        "index" => run_index(&root, &opts),
        "gates" => run_gates(&root, &opts),
        "mutate" => run_mutate(&root, &opts),
        "affected" => run_affected(&opts),
        "closure" => run_closure(&root, &opts),
        "cache-check" => run_cache_check(&opts),
        "cache-record" => run_cache_record(&opts),
        "gc" => run_gc(&opts),
        "status" => run_status(&opts),
        other => {
            eprintln!(cli_message!(graph_unknown), other);
            3
        }
    }
}

fn parse_opts(root: &Path, args: &[String]) -> GraphOpts {
    let mut db_path = default_repo_hypergraph_path(root);
    let mut base_rev = None;
    let mut jobs = std::thread::available_parallelism()
        .map_or(4, std::num::NonZeroUsize::get)
        .min(8);
    let mut min_score = 80.0_f64;
    let mut json = false;
    let mut positional = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" if i + 1 < args.len() => {
                db_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--base" if i + 1 < args.len() => {
                base_rev = Some(args[i + 1].clone());
                i += 2;
            }
            "--jobs" if i + 1 < args.len() => {
                jobs = args[i + 1].parse().unwrap_or(jobs);
                i += 2;
            }
            "--min-score" if i + 1 < args.len() => {
                min_score = args[i + 1].parse().unwrap_or(min_score);
                i += 2;
            }
            "--json" => {
                json = true;
                i += 1;
            }
            other => {
                positional.push(other.to_string());
                i += 1;
            }
        }
    }
    GraphOpts {
        db_path,
        base_rev,
        jobs,
        min_score,
        json,
        positional,
    }
}

fn open_store(db_path: &Path) -> Option<SqliteHyperGraph> {
    match SqliteHyperGraph::open(db_path) {
        Ok(store) => Some(store),
        Err(err) => {
            eprintln!(cli_message!(graph_open), db_path.display(), err);
            None
        }
    }
}

fn run_index(root: &Path, opts: &GraphOpts) -> u8 {
    let Some(mut store) = open_store(&opts.db_path) else {
        return 4;
    };
    match index_repo(&mut store, root) {
        Ok(summary) => {
            if opts.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).unwrap_or_default()
                );
            } else {
                println!(
                    "hypergraph index: scanned={} updated={} skipped={} unloaded={} elapsed={}ms",
                    summary.scanned,
                    summary.updated,
                    summary.skipped,
                    summary.unloaded,
                    summary.elapsed_ms
                );
            }
            0
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "index", err);
            1
        }
    }
}

fn run_gates(root: &Path, opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return 4;
    };
    let compiler = current_exe_sha256();
    match run_quality_gates(&store, root, compiler) {
        Ok(report) => {
            if opts.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            } else {
                println!(
                    "hypergraph gates: passed={} files={} stride={} formal={} mut_sites={} violations={} elapsed={}ms",
                    report.passed,
                    report.files_checked,
                    report.stride_controls,
                    report.formal_artifacts,
                    report.mutable_sites,
                    report.violations.len(),
                    report.elapsed_ms
                );
                for v in &report.violations {
                    eprintln!(cli_message!(graph_violation), v.rule, v.subject, v.detail);
                }
            }
            u8::from(!report.passed)
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "gates", err);
            1
        }
    }
}

fn run_mutate(root: &Path, opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return 4;
    };
    let base = opts
        .base_rev
        .clone()
        .unwrap_or_else(|| resolve_base_rev(root));
    let compiler = current_exe_sha256();
    match run_bundled_mutations(&store, root, &base, compiler, opts.jobs, opts.min_score) {
        Ok(report) => {
            if opts.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            } else {
                println!(
                    "hypergraph mutate: passed={} base={} crates={} elapsed={}ms",
                    report.passed,
                    report.base_rev,
                    report.crates.len(),
                    report.elapsed_ms
                );
                for c in &report.crates {
                    println!(
                        "  {} cached={} score={:.1}% killed={}/{} survived={} timeout={} elapsed={}ms",
                        c.crate_name,
                        c.cached,
                        c.score_pct,
                        c.killed,
                        c.total,
                        c.survived,
                        c.timeout,
                        c.elapsed_ms
                    );
                }
            }
            u8::from(!report.passed)
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "mutate", err);
            1
        }
    }
}

fn run_affected(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return 4;
    };
    match store.query_affected(&opts.positional) {
        Ok(items) => {
            for item in items {
                println!("{item}");
            }
            0
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "affected", err);
            1
        }
    }
}

fn run_closure(root: &Path, opts: &GraphOpts) -> u8 {
    if opts.positional.len() == 1
        && let Some(krate) = opts.positional[0].strip_prefix("crate:")
    {
        let Some(store) = open_store(&opts.db_path) else {
            return 4;
        };
        return match store.crate_closure_digest(krate) {
            Ok(digest) => {
                println!("{digest}");
                0
            }
            Err(err) => {
                eprintln!(cli_message!(graph_failed), "closure", err);
                1
            }
        };
    }
    match SqliteHyperGraph::paths_closure_digest(root, &opts.positional) {
        Ok(digest) => {
            println!("{digest}");
            0
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "closure", err);
            1
        }
    }
}

fn run_cache_check(opts: &GraphOpts) -> u8 {
    if opts.positional.len() < 2 {
        eprintln!(cli_message!(graph_usage));
        return 3;
    }
    let Ok(store) = SqliteHyperGraph::open(&opts.db_path) else {
        return 1;
    };
    let compiler = current_exe_sha256();
    match store.check_gate_cached(&opts.positional[0], &opts.positional[1], compiler) {
        Ok(Some(_)) => 0,
        _ => 1,
    }
}

fn run_cache_record(opts: &GraphOpts) -> u8 {
    if opts.positional.len() < 3 {
        eprintln!(cli_message!(graph_usage));
        return 3;
    }
    let Some(store) = open_store(&opts.db_path) else {
        return 4;
    };
    let samples = opts
        .positional
        .get(3)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let elapsed_ns = opts
        .positional
        .get(4)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let compiler = current_exe_sha256();
    match store.record_gate_run(
        &opts.positional[0],
        &opts.positional[1],
        compiler,
        &opts.positional[2],
        samples,
        elapsed_ns,
    ) {
        Ok(_) => 0,
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "cache-record", err);
            1
        }
    }
}

fn run_gc(opts: &GraphOpts) -> u8 {
    let Some(mut store) = open_store(&opts.db_path) else {
        return 4;
    };
    let compiler = current_exe_sha256();
    match store.gc_stale_edges(compiler) {
        Ok((edges, nodes)) => {
            println!("hypergraph gc: unloaded_edges={edges} pruned_nodes={nodes}");
            0
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "gc", err);
            1
        }
    }
}

fn run_status(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return 4;
    };
    match store.stats() {
        Ok(stats) => {
            if opts.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&stats).unwrap_or_default()
                );
            } else {
                println!(
                    "=== PRPL Hypergraph Quality Readout ===\n\
                     graph:   nodes={} edges={} incidence={}\n\
                     index:   files={} stride_controls={} formal_proofs={} mut_sites={}\n\
                     mutants: runs={} killed={} survived={}\n\
                     gates:   recorded={}",
                    stats.nodes,
                    stats.edges,
                    stats.incidence,
                    stats.indexed_files,
                    stats.stride_controls,
                    stats.formal_artifacts,
                    stats.mutable_sites,
                    stats.mutant_runs,
                    stats.mutants_killed,
                    stats.mutants_survived,
                    stats.gate_runs
                );
                for g in &stats.gates {
                    println!(
                        "  [{:<5}] {:<28} samples={:<6} elapsed={}ms",
                        g.status.to_uppercase(),
                        g.gate,
                        g.samples,
                        g.elapsed_ms
                    );
                }
            }
            0
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "status", err);
            1
        }
    }
}
