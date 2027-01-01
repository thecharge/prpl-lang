//! `prpl graph` subcommand: embedded `SQLite` 3-table `UUIDv7` hypergraph CLI.
//!
//! Replaces external Python hypergraph, stage-cache, standards, and mutation scripts
//! with native Rust execution backed directly by `prpl_query::SqliteHyperGraph`.

#[path = "commands_graph_analytics.rs"]
mod commands_graph_analytics;
#[path = "commands_graph_fix.rs"]
mod commands_graph_fix;
#[path = "commands_graph_policy.rs"]
mod commands_graph_policy;
#[path = "commands_graph_query.rs"]
mod commands_graph_query;

use prpl_constants::graph::{
    DEFAULT_CLONE_MIN_SIM, DEFAULT_DIFFUSION_ALPHA, DEFAULT_DIFFUSION_STEPS,
    DEFAULT_MIN_MUTATION_SCORE, DEFAULT_MUTATION_JOBS, EXIT_COMPILE, EXIT_FAIL, EXIT_INTERNAL,
    EXIT_OK,
};
use prpl_diag::cli_message;
use prpl_query::hypervec_analysis::{
    FuzzTraceRecord, compute_cut_impact, compute_temporal_drift, diff_symbol_facets,
    ingest_fuzz_trace, propagate_risk, rank_fuzz_targets, record_snapshot_with_options,
};
use prpl_query::mutate_engine::{
    resolve_base_rev, run_bundled_mutations_with_options, run_repo_schemata_campaign,
};
use prpl_query::packed_csr::verify_csr_parity;
use prpl_query::release_plan::compute_release_plan;
use prpl_query::repo_index::{
    GateViolation, IndexOptions, index_repo_with_options, run_quality_gates,
};
use prpl_query::unified_analyzer::evaluate_unified_gates;
use prpl_query::{
    SqliteHyperGraph, current_exe_sha256, default_repo_hypergraph_path, rustc_version_digest,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MutateMode {
    Bundled { prioritize: bool },
    Schemata { fail_fast: bool },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AdapterOptIn {
    Disabled,
    Enabled,
}

struct GraphOpts {
    db_path: PathBuf,
    base_rev: Option<String>,
    jobs: usize,
    min_score: f64,
    min_sim: f32,
    alpha: f32,
    steps: usize,
    clone_kind: String,
    limit: usize,
    mutate_mode: MutateMode,
    force: bool,
    json: bool,
    strict: bool,
    stage: Option<String>,
    include_dirs: Vec<String>,
    exclude_dirs: Vec<String>,
    adapter_opt_in: AdapterOptIn,
    adapter_dir: Option<PathBuf>,
    positional: Vec<String>,
}

/// Entry point for `prpl graph <subcommand>`.
pub fn cmd_graph(args: &[String]) -> u8 {
    let Some((sub, rest)) = args.split_first() else {
        eprintln!(cli_message!(graph_usage));
        return EXIT_COMPILE;
    };
    if matches!(sub.as_str(), "--help" | "-h" | "help") {
        println!("{}", graph_help_text());
        return EXIT_OK;
    }
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match sub.as_str() {
        "analyze" => return crate::commands_graph_analyze::cmd_graph_analyze(&root, rest),
        "fix" => return commands_graph_fix::cmd_graph_fix(&root, rest),
        "policy" => return commands_graph_policy::cmd_graph_policy(&root, rest),
        "query" => return commands_graph_query::cmd_graph_query(&root, rest),
        "compact-check" | "export-gbdt-smt" | "debt" => {
            return commands_graph_analytics::cmd_graph_analytics(sub.as_str(), &root, rest);
        }
        "receipt" => return crate::commands_graph_migrate::cmd_graph_receipt(rest),
        "migrate" | "export" | "import" | "inspect-snapshot" | "test-crates" => {
            return crate::commands_graph_migrate::cmd_graph_migrate(sub.as_str(), &root, rest);
        }
        _ => {}
    }
    let opts = match parse_opts(&root, rest) {
        Ok(opts) => opts,
        Err(msg) => {
            eprintln!(cli_message!(graph_failed), sub, msg);
            return EXIT_COMPILE;
        }
    };
    dispatch_graph_sub(sub.as_str(), &root, &opts)
}

fn dispatch_graph_sub(sub: &str, root: &Path, opts: &GraphOpts) -> u8 {
    if let Some(code) = dispatch_analysis_sub(sub, root, opts) {
        return code;
    }
    match sub {
        "index" => run_index(root, opts),
        "gates" => run_gates(root, opts),
        "mutate" => run_mutate(root, opts),
        "release-plan" => run_release_plan(root, opts),
        "affected" => run_affected(opts),
        "closure" => run_closure(root, opts),
        "cache-check" => run_cache_check(opts),
        "cache-record" => run_cache_record(opts),
        "gc" => run_gc(opts),
        "status" => run_status(opts),
        "verify-csr" => run_verify_csr(opts),
        "diff-facets" => run_diff_facets(root, opts),
        "ingest-receipt" => run_ingest_receipt(opts),
        other => {
            eprintln!(cli_message!(graph_unknown), other);
            EXIT_COMPILE
        }
    }
}

fn dispatch_analysis_sub(sub: &str, root: &Path, opts: &GraphOpts) -> Option<u8> {
    Some(match sub {
        "clones" => run_clones(opts),
        "supply-chain" => run_supply_chain(opts),
        "triage" => run_triage(root, opts),
        "propagate" => run_propagate(opts),
        "fuzz-targets" => run_fuzz_targets(opts),
        "fuzz-ingest" => run_fuzz_ingest(opts),
        "snapshot" => run_snapshot(opts),
        "drift" => run_drift(opts),
        "impact" => run_impact(opts),
        _ => return None,
    })
}

fn parse_opts(root: &Path, args: &[String]) -> Result<GraphOpts, String> {
    let mut opts = GraphOpts {
        db_path: default_repo_hypergraph_path(root),
        base_rev: None,
        jobs: std::thread::available_parallelism()
            .map_or(4, std::num::NonZeroUsize::get)
            .min(DEFAULT_MUTATION_JOBS),
        min_score: DEFAULT_MIN_MUTATION_SCORE,
        min_sim: DEFAULT_CLONE_MIN_SIM,
        alpha: DEFAULT_DIFFUSION_ALPHA,
        steps: DEFAULT_DIFFUSION_STEPS,
        clone_kind: "all".to_string(),
        limit: 25,
        mutate_mode: MutateMode::Bundled { prioritize: false },
        force: false,
        json: false,
        strict: false,
        stage: None,
        include_dirs: Vec::new(),
        exclude_dirs: Vec::new(),
        adapter_opt_in: AdapterOptIn::Disabled,
        adapter_dir: None,
        positional: Vec::new(),
    };
    let mut i = 0;
    while i < args.len() {
        i += apply_opt(&mut opts, args, i)?;
    }
    Ok(opts)
}

fn parse_bounded_f32(flag: &str, raw: Option<&String>, lo: f32, hi: f32) -> Result<f32, String> {
    let Some(v) = raw else {
        return Err(format!(cli_message!(graph_option_missing), flag, lo, hi));
    };
    let parsed: f32 = v
        .parse()
        .map_err(|_| format!(cli_message!(graph_option_invalid), v, flag, lo, hi))?;
    if !parsed.is_finite() || !(lo..=hi).contains(&parsed) {
        return Err(format!(cli_message!(graph_option_range), v, flag, lo, hi));
    }
    Ok(parsed)
}

fn require_flag_value<'a>(flag: &str, raw: Option<&'a String>) -> Result<&'a String, String> {
    match raw {
        Some(v) if !v.starts_with("--") => Ok(v),
        _ => Err(format!(cli_message!(graph_flag_value_missing), flag)),
    }
}

fn apply_opt(opts: &mut GraphOpts, args: &[String], i: usize) -> Result<usize, String> {
    let flag = args[i].as_str();
    let next = args.get(i + 1);
    if let Some(step) = apply_scalar_opt(opts, flag, next)? {
        return Ok(step);
    }
    if let Some(step) = apply_list_or_toggle_opt(opts, flag, next)? {
        return Ok(step);
    }
    if flag.starts_with("--") {
        return Err(format!(cli_message!(graph_unknown_flag), flag));
    }
    opts.positional.push(flag.to_string());
    Ok(1)
}

fn apply_scalar_opt(
    opts: &mut GraphOpts,
    flag: &str,
    next: Option<&String>,
) -> Result<Option<usize>, String> {
    match flag {
        "--min-sim" => {
            opts.min_sim = parse_bounded_f32(flag, next, -1.0, 1.0)?;
            return Ok(Some(2));
        }
        "--alpha" => {
            opts.alpha = parse_bounded_f32(flag, next, 0.0, 1.0)?;
            return Ok(Some(2));
        }
        "--db" | "--base" | "--jobs" | "--min-score" | "--steps" | "--kind" | "--limit"
        | "--stage" | "--adapter-dir" => {
            let v = require_flag_value(flag, next)?;
            apply_str_or_num_opt(opts, flag, v);
            return Ok(Some(2));
        }
        _ => {}
    }
    Ok(None)
}

fn apply_str_or_num_opt(opts: &mut GraphOpts, flag: &str, v: &str) {
    match flag {
        "--db" => opts.db_path = PathBuf::from(v),
        "--base" => opts.base_rev = Some(v.to_string()),
        "--jobs" => opts.jobs = v.parse().unwrap_or(opts.jobs),
        "--min-score" => opts.min_score = v.parse().unwrap_or(opts.min_score),
        "--steps" => opts.steps = v.parse().unwrap_or(opts.steps),
        "--kind" => opts.clone_kind = v.to_string(),
        "--limit" => opts.limit = v.parse().unwrap_or(opts.limit),
        "--stage" => opts.stage = Some(v.to_string()),
        "--adapter-dir" => opts.adapter_dir = Some(PathBuf::from(v)),
        _ => {}
    }
}

fn apply_list_or_toggle_opt(
    opts: &mut GraphOpts,
    flag: &str,
    next: Option<&String>,
) -> Result<Option<usize>, String> {
    let step = match flag {
        "--include" => {
            opts.include_dirs
                .push(require_flag_value(flag, next)?.clone());
            2
        }
        "--exclude" => {
            opts.exclude_dirs
                .push(require_flag_value(flag, next)?.clone());
            2
        }
        "--prioritize" => {
            if let MutateMode::Bundled { prioritize } = &mut opts.mutate_mode {
                *prioritize = true;
            }
            1
        }
        "--schemata" => {
            let ff = matches!(opts.mutate_mode, MutateMode::Schemata { fail_fast: true });
            opts.mutate_mode = MutateMode::Schemata { fail_fast: ff };
            1
        }
        "--fail-fast" => {
            opts.mutate_mode = MutateMode::Schemata { fail_fast: true };
            1
        }
        "--force" => {
            opts.force = true;
            1
        }
        "--json" => {
            opts.json = true;
            1
        }
        "--strict" => {
            opts.strict = true;
            1
        }
        "--allow-adapters" => {
            opts.adapter_opt_in = AdapterOptIn::Enabled;
            1
        }
        _ => return Ok(None),
    };
    Ok(Some(step))
}

macro_rules! print_json {
    ($val:expr) => {
        println!("{}", serde_json::to_string_pretty($val).unwrap_or_default());
    };
}

fn usage_err() -> u8 {
    eprintln!(cli_message!(graph_usage));
    EXIT_COMPILE
}

fn fail_graph(sub: &str, err: impl std::fmt::Display) -> u8 {
    eprintln!(cli_message!(graph_failed), sub, err);
    EXIT_FAIL
}

pub(crate) fn graph_help_text() -> &'static str {
    "Usage: prpl graph <subcommand> [options]\n\nSubcommands:\n  index [--allow-adapters] [--adapter-dir <dir>]   Index repository files into the hypergraph\n  query [--views <dir>] [--file <sql>] [--json]    Run read-only SQL/HQL queries against the graph\n  status                                           Show hypergraph stats and cached gates\n  gates [--strict]                                 Run quality and regression gates\n  policy [list|check|test|explain|enable|disable]  Manage graph policy rules\n  affected                                         Query nodes affected by changed files\n  test-crates                                      Resolve impacted workspace crates\n  mutate                                           Run mutation testing campaign\n  release-plan                                     Compute release readiness plan\n  snapshot                                         Record a hypergraph snapshot\n"
}

fn open_store(db_path: &Path) -> Option<SqliteHyperGraph> {
    SqliteHyperGraph::open(db_path)
        .map_err(|err| eprintln!(cli_message!(graph_open), db_path.display(), err))
        .ok()
}

fn run_index(root: &Path, opts: &GraphOpts) -> u8 {
    let Some(mut store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let idx_opts = IndexOptions {
        include_dirs: opts.include_dirs.clone(),
        exclude_dirs: opts.exclude_dirs.clone(),
        allow_adapters: opts.adapter_opt_in == AdapterOptIn::Enabled,
        adapter_dir: opts.adapter_dir.clone(),
    };
    match index_repo_with_options(&mut store, root, &idx_opts) {
        Ok(summary) => {
            if opts.json {
                print_json!(&summary);
            } else {
                println!(
                    cli_message!(graph_index_summary),
                    summary.scanned,
                    summary.updated,
                    summary.skipped,
                    summary.unloaded,
                    summary.elapsed_ms
                );
            }
            EXIT_OK
        }
        Err(err) => fail_graph("index", err),
    }
}

fn run_gates(root: &Path, opts: &GraphOpts) -> u8 {
    let wall_start = Instant::now();
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let mut report = match run_quality_gates(&store, root, current_exe_sha256()) {
        Ok(r) => r,
        Err(err) => return fail_graph("gates", err),
    };
    let mut unified_advisories: Vec<GateViolation> = Vec::new();
    let mut policy_receipt = None;
    if opts.strict {
        let unified_start = Instant::now();
        let findings = match evaluate_unified_gates(&store, root) {
            Ok(f) => f,
            Err(err) => return fail_graph("gates", err),
        };
        for f in findings {
            if is_blocking_prod_unified(&f) {
                report.violations.push(f);
            } else {
                unified_advisories.push(f);
            }
        }
        prpl_query::gates::gate_anti_regression_invariants(root, &mut report.violations);
        report.unified_ms = u64::try_from(unified_start.elapsed().as_millis()).unwrap_or(u64::MAX);
        let policy_start = Instant::now();
        policy_receipt = commands_graph_policy::apply_policy_engine_gate(
            root,
            &store,
            opts.stage.as_deref(),
            &mut report.violations,
        );
        report.policy_ms = u64::try_from(policy_start.elapsed().as_millis()).unwrap_or(u64::MAX);
        report.passed = report.violations.is_empty();
    }
    report.elapsed_ms = u64::try_from(wall_start.elapsed().as_millis()).unwrap_or(u64::MAX);
    commands_graph_policy::emit_gates_output(
        &report,
        opts.strict,
        opts.json,
        &unified_advisories,
        policy_receipt.as_ref(),
    );
    if report.passed { EXIT_OK } else { EXIT_FAIL }
}

fn is_blocking_prod_unified(v: &GateViolation) -> bool {
    let s = v
        .subject
        .strip_prefix("fn:")
        .or_else(|| v.subject.strip_prefix("file:"))
        .unwrap_or(v.subject.as_str());
    let non_prod = s.starts_with("tests/")
        || s.contains("/tests/")
        || s.starts_with("scripts/")
        || s.starts_with("examples/")
        || s.starts_with("benchmarks/")
        || s.ends_with("_test.rs");
    if non_prod || v.rule == "sast_source_to_sink_reachability" {
        return false;
    }
    if v.rule == "loop_transitive_alloc_leak" {
        return v.detail.contains("loop_kind:while") || v.detail.contains("loop_kind:forever");
    }
    true
}

fn run_mutate(root: &Path, opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let base = opts
        .base_rev
        .clone()
        .unwrap_or_else(|| resolve_base_rev(root));
    let compiler = rustc_version_digest();
    let prioritize = match opts.mutate_mode {
        MutateMode::Schemata { fail_fast } => {
            return run_mutate_schemata(&store, root, &base, compiler, opts, fail_fast);
        }
        MutateMode::Bundled { prioritize } => prioritize,
    };
    match run_bundled_mutations_with_options(
        &store,
        root,
        &base,
        compiler,
        opts.jobs,
        opts.min_score,
        prioritize,
    ) {
        Ok(report) => {
            if opts.json {
                print_json!(&report);
            } else {
                println!(
                    cli_message!(graph_mutate_summary),
                    report.passed,
                    report.base_rev,
                    report.crates.len(),
                    report.elapsed_ms
                );
                for c in &report.crates {
                    println!(
                        cli_message!(graph_mutate_crate),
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
            if report.passed { EXIT_OK } else { EXIT_FAIL }
        }
        Err(err) => fail_graph("mutate", err),
    }
}

fn run_mutate_schemata(
    store: &SqliteHyperGraph,
    root: &Path,
    base: &str,
    compiler: &str,
    opts: &GraphOpts,
    fail_fast: bool,
) -> u8 {
    match run_repo_schemata_campaign(store, root, base, compiler, fail_fast) {
        Ok(report) => {
            if opts.json {
                print_json!(&report);
            } else {
                println!(
                    cli_message!(graph_mutate_schemata_summary),
                    report.passed,
                    base,
                    report.builds,
                    report.cached_hits,
                    report.executed,
                    report.killed,
                    report.killed + report.survived,
                    report.survived,
                    report.score_pct,
                    report.elapsed_ms
                );
            }
            if report.passed { EXIT_OK } else { EXIT_FAIL }
        }
        Err(err) => fail_graph("mutate", err),
    }
}

fn run_affected(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match store.query_affected(&opts.positional) {
        Ok(items) => {
            for item in items {
                println!("{item}");
            }
            EXIT_OK
        }
        Err(err) => fail_graph("affected", err),
    }
}

fn run_closure(root: &Path, opts: &GraphOpts) -> u8 {
    if opts.positional.len() == 1
        && let Some(krate) = opts.positional[0].strip_prefix("crate:")
    {
        let Some(store) = open_store(&opts.db_path) else {
            return EXIT_INTERNAL;
        };
        return match store.crate_closure_digest(krate) {
            Ok(digest) => {
                println!("{digest}");
                EXIT_OK
            }
            Err(err) => fail_graph("closure", err),
        };
    }
    match SqliteHyperGraph::paths_closure_digest(root, &opts.positional) {
        Ok(digest) => {
            println!("{digest}");
            EXIT_OK
        }
        Err(err) => fail_graph("closure", err),
    }
}

fn run_cache_check(opts: &GraphOpts) -> u8 {
    if opts.positional.len() < 2 {
        return usage_err();
    }
    let Ok(store) = SqliteHyperGraph::open(&opts.db_path) else {
        return EXIT_FAIL;
    };
    let compiler = current_exe_sha256();
    match store.check_gate_cached(&opts.positional[0], &opts.positional[1], compiler) {
        Ok(Some(_)) => EXIT_OK,
        _ => EXIT_FAIL,
    }
}

fn run_cache_record(opts: &GraphOpts) -> u8 {
    if opts.positional.len() < 3 {
        return usage_err();
    }
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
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
        Ok(_) => EXIT_OK,
        Err(err) => fail_graph("cache-record", err),
    }
}

fn run_gc(opts: &GraphOpts) -> u8 {
    let Some(mut store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let compiler = current_exe_sha256();
    match store.gc_stale_edges(compiler) {
        Ok((edges, nodes)) => {
            println!(cli_message!(graph_gc_summary), edges, nodes);
            EXIT_OK
        }
        Err(err) => fail_graph("gc", err),
    }
}

fn run_status(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match store.stats() {
        Ok(stats) => {
            if opts.json {
                print_json!(&stats);
            } else {
                println!(
                    cli_message!(graph_status_summary),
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
                        cli_message!(graph_status_gate),
                        g.status.to_uppercase(),
                        g.gate,
                        g.samples,
                        g.elapsed_ms
                    );
                }
            }
            EXIT_OK
        }
        Err(err) => fail_graph("status", err),
    }
}

fn run_clones(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let mut clusters = Vec::new();
    let want_t2 = matches!(opts.clone_kind.as_str(), "all" | "type1" | "type2");
    let want_t3 = matches!(opts.clone_kind.as_str(), "all" | "type3");
    if want_t2 {
        match store.query_type2_clones(opts.limit) {
            Ok(mut c) => clusters.append(&mut c),
            Err(err) => return fail_graph("clones", err),
        }
    }
    if want_t3 {
        match store.query_type3_clones_report(opts.min_sim, opts.limit) {
            Ok(mut rep) => clusters.append(&mut rep.clusters),
            Err(err) => return fail_graph("clones", err),
        }
    }
    if opts.json {
        print_json!(&clusters);
    } else {
        for c in &clusters {
            println!(
                cli_message!(graph_clone_row),
                c.kind,
                c.similarity,
                c.signature,
                c.members.join(", ")
            );
        }
    }
    EXIT_OK
}

fn run_supply_chain(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match store.query_supply_chain() {
        Ok(report) => {
            if opts.json {
                print_json!(&report);
            } else {
                println!(
                    cli_message!(graph_supply_chain_summary),
                    report.external_crates, report.c11_sink_files, report.c11_sink_edges
                );
                for (file, cnt) in &report.top_c11_files {
                    println!(cli_message!(graph_supply_chain_row), cnt, file);
                }
            }
            EXIT_OK
        }
        Err(err) => fail_graph("supply-chain", err),
    }
}

fn run_triage(root: &Path, opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let compiler = current_exe_sha256();
    match store.query_fail_closed_triage(root, compiler, opts.limit) {
        Ok(entries) => {
            if opts.json {
                print_json!(&entries);
            } else {
                for e in &entries {
                    println!(
                        cli_message!(graph_triage_row),
                        e.priority, e.source, e.rule, e.subject, e.detail
                    );
                }
            }
            EXIT_OK
        }
        Err(err) => fail_graph("triage", err),
    }
}

fn run_propagate(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match propagate_risk(&store, opts.alpha, opts.steps, opts.limit) {
        Ok(rows) => {
            if opts.json {
                print_json!(&rows);
            } else {
                for r in &rows {
                    println!(
                        cli_message!(graph_propagate_row),
                        r.diffused_risk, r.initial_risk, r.observed, r.node_key
                    );
                }
            }
            EXIT_OK
        }
        Err(err) => fail_graph("propagate", err),
    }
}

fn run_fuzz_targets(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match rank_fuzz_targets(&store, opts.alpha, opts.steps, opts.limit) {
        Ok(rows) => {
            if opts.json {
                print_json!(&rows);
            } else {
                for r in &rows {
                    println!(
                        cli_message!(graph_fuzz_target_row),
                        r.score, r.diffused_risk, r.centrality, r.anomaly, r.observed, r.node_key
                    );
                }
            }
            EXIT_OK
        }
        Err(err) => fail_graph("fuzz-targets", err),
    }
}

fn run_fuzz_ingest(opts: &GraphOpts) -> u8 {
    let Some(path) = opts.positional.first() else {
        return usage_err();
    };
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) => return fail_graph("fuzz-ingest", format!("failed to read '{path}': {err}")),
    };
    let traces: Vec<FuzzTraceRecord> = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(err) => return fail_graph("fuzz-ingest", format!("failed to parse '{path}': {err}")),
    };
    match ingest_fuzz_trace(&store, &traces) {
        Ok(n) => {
            println!(cli_message!(graph_fuzz_ingest_summary), n);
            EXIT_OK
        }
        Err(err) => fail_graph("fuzz-ingest", err),
    }
}

fn run_snapshot(opts: &GraphOpts) -> u8 {
    let Some(snap_id) = opts.positional.first() else {
        return usage_err();
    };
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match record_snapshot_with_options(&store, snap_id, opts.force) {
        Ok(rep) => {
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                println!(
                    cli_message!(graph_snapshot_summary),
                    rep.snap_id, rep.edges, rep.vectors
                );
            }
            EXIT_OK
        }
        Err(err) => fail_graph("snapshot", err),
    }
}

fn run_drift(opts: &GraphOpts) -> u8 {
    if opts.positional.len() < 2 {
        return usage_err();
    }
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match compute_temporal_drift(&store, &opts.positional[0], &opts.positional[1], opts.limit) {
        Ok(rep) => {
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                println!(
                    cli_message!(graph_drift_summary),
                    rep.from_snap,
                    rep.to_snap,
                    rep.added_edges,
                    rep.deleted_edges,
                    rep.hed_raw,
                    rep.hed_normalized,
                    rep.drifted_nodes.len()
                );
                for d in &rep.drifted_nodes {
                    println!(cli_message!(graph_drift_row), d.cosine_drift, d.node_key);
                }
            }
            EXIT_OK
        }
        Err(err) => fail_graph("drift", err),
    }
}

fn run_impact(opts: &GraphOpts) -> u8 {
    let Some(target) = opts.positional.first() else {
        return usage_err();
    };
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match compute_cut_impact(&store, target) {
        Ok(rep) => {
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                println!(
                    cli_message!(graph_impact_summary),
                    rep.target,
                    rep.baseline_reach,
                    rep.post_cut_reach,
                    rep.delta_reach,
                    rep.sensitivity,
                    rep.affected_nodes.len()
                );
            }
            EXIT_OK
        }
        Err(err) => fail_graph("impact", err),
    }
}

fn run_release_plan(root: &Path, opts: &GraphOpts) -> u8 {
    let Some(mut store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let base = opts
        .base_rev
        .clone()
        .unwrap_or_else(|| resolve_base_rev(root));
    let compiler = current_exe_sha256();
    match compute_release_plan(&mut store, root, &base, compiler) {
        Ok(plan) => {
            if opts.json {
                print_json!(&plan);
            } else {
                println!(
                    cli_message!(graph_release_plan_summary),
                    plan.tag,
                    plan.gates_passed,
                    plan.dirty_tasks.len(),
                    plan.cached_tasks.len(),
                    plan.requires_package_rebuild,
                    plan.requires_site_rebuild,
                    plan.requires_zenodo_publish,
                    plan.ready_to_release
                );
            }
            if plan.gates_passed {
                EXIT_OK
            } else {
                EXIT_FAIL
            }
        }
        Err(err) => fail_graph("release-plan", err),
    }
}

fn run_verify_csr(opts: &GraphOpts) -> u8 {
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match verify_csr_parity(&store) {
        Ok(rep) => {
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                println!(
                    cli_message!(graph_verify_csr_summary),
                    rep.passed,
                    rep.nodes,
                    rep.edges,
                    rep.incidence,
                    rep.payload_bytes,
                    rep.total_bytes,
                    rep.topology_checksum
                );
            }
            if rep.passed { EXIT_OK } else { EXIT_FAIL }
        }
        Err(err) => fail_graph("verify-csr", err),
    }
}

fn run_ingest_receipt(opts: &GraphOpts) -> u8 {
    let Some(path) = opts.positional.first() else {
        return usage_err();
    };
    let Some(mut store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    let res = std::fs::read_to_string(path).and_then(|raw| {
        prpl_query::assurance_schema::ingest_assurance_receipt_json(&mut store, &raw)
    });
    match res {
        Ok(s) => {
            print_json!(&s);
            if s.passed { EXIT_OK } else { EXIT_FAIL }
        }
        Err(err) => fail_graph("ingest-receipt", format!("{path}: {err}")),
    }
}

fn run_diff_facets(root: &Path, opts: &GraphOpts) -> u8 {
    let Some(symbol) = opts.positional.first() else {
        return usage_err();
    };
    let Some(store) = open_store(&opts.db_path) else {
        return EXIT_INTERNAL;
    };
    match diff_symbol_facets(&store, root, symbol) {
        Ok(rep) => {
            if opts.json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                let names: Vec<&str> = rep.changed_facets.iter().map(|f| f.as_str()).collect();
                println!(
                    cli_message!(graph_diff_facets_summary),
                    rep.symbol,
                    rep.has_baseline,
                    names.join(",")
                );
            }
            EXIT_OK
        }
        Err(err) => fail_graph("diff-facets", err),
    }
}

#[cfg(test)]
#[path = "commands_graph_tests.rs"]
mod tests;
