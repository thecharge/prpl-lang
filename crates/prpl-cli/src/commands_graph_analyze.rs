//! CLI handler for `prpl graph analyze` (Unified Hypergraph + `HyperVec` Strategy Pipeline).

use prpl_constants::graph::{EXIT_COMPILE, EXIT_FAIL, EXIT_INTERNAL, EXIT_OK};
use prpl_diag::cli_message;
use prpl_query::unified_analyzer::{
    AnalysisConfig, AnalysisDomain, UnifiedAnalysisReport, analyze_workspace_with_config,
    is_blocking_gate_finding,
};
use prpl_query::{SqliteHyperGraph, default_repo_hypergraph_path};
use std::path::{Path, PathBuf};

struct AnalyzeCliOpts {
    db_path: PathBuf,
    config_path: Option<PathBuf>,
    domains: Vec<AnalysisDomain>,
    strategies: Vec<String>,
    json: bool,
    strict: bool,
}

/// Entry point for `prpl graph analyze [--db <path>] [--config <toml>] [--domain <d>] [--strategy <s>] [--json] [--strict]`.
pub(crate) fn cmd_graph_analyze(root: &Path, args: &[String]) -> u8 {
    let opts = match parse_analyze_opts(root, args) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!(cli_message!(graph_failed), "analyze", msg);
            return EXIT_COMPILE;
        }
    };
    let mut cfg = match load_config(root, opts.config_path.as_deref()) {
        Ok(c) => c,
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "analyze", err);
            return EXIT_FAIL;
        }
    };
    for d in opts.domains {
        cfg.enabled_domains.insert(d);
    }
    for s in opts.strategies {
        cfg.enabled_strategies.insert(s);
    }
    let store = match SqliteHyperGraph::open(&opts.db_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!(cli_message!(graph_open), opts.db_path.display(), err);
            return EXIT_INTERNAL;
        }
    };
    let fail_on = cfg.fail_on_severity;
    match analyze_workspace_with_config(&store, root, cfg) {
        Ok(report) => {
            let blocked = opts.strict
                && report
                    .findings
                    .iter()
                    .any(|f| is_blocking_gate_finding(f, fail_on));
            if opts.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            } else {
                print_human_report(&report);
            }
            if blocked { EXIT_FAIL } else { EXIT_OK }
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "analyze", err);
            EXIT_FAIL
        }
    }
}

fn load_config(root: &Path, explicit: Option<&Path>) -> std::io::Result<AnalysisConfig> {
    if let Some(path) = explicit {
        let raw = std::fs::read_to_string(path)?;
        return AnalysisConfig::from_toml_str(&raw);
    }
    AnalysisConfig::load_from_workspace(root)
}

fn parse_analyze_opts(root: &Path, args: &[String]) -> Result<AnalyzeCliOpts, String> {
    let mut opts = AnalyzeCliOpts {
        db_path: default_repo_hypergraph_path(root),
        config_path: None,
        domains: Vec::new(),
        strategies: Vec::new(),
        json: false,
        strict: false,
    };
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let next = args.get(i + 1);
        match flag {
            "--json" => {
                opts.json = true;
                i += 1;
            }
            "--strict" => {
                opts.strict = true;
                i += 1;
            }
            "--db" | "--config" | "--domain" | "--strategy" => {
                let val = require_val(flag, next)?;
                apply_analyze_val(&mut opts, flag, val)?;
                i += 2;
            }
            other => return Err(format!(cli_message!(graph_unknown_flag), other)),
        }
    }
    Ok(opts)
}

fn require_val<'a>(flag: &str, raw: Option<&'a String>) -> Result<&'a str, String> {
    match raw {
        Some(v) if !v.starts_with("--") => Ok(v.as_str()),
        _ => Err(format!(cli_message!(graph_flag_value_missing), flag)),
    }
}

fn apply_analyze_val(opts: &mut AnalyzeCliOpts, flag: &str, val: &str) -> Result<(), String> {
    match flag {
        "--db" => opts.db_path = PathBuf::from(val),
        "--config" => opts.config_path = Some(PathBuf::from(val)),
        "--domain" => {
            let Some(domain) = AnalysisDomain::parse_str(val) else {
                return Err(format!(cli_message!(graph_unknown), val));
            };
            opts.domains.push(domain);
        }
        "--strategy" => opts.strategies.push(val.to_string()),
        _ => {}
    }
    Ok(())
}

fn print_human_report(report: &UnifiedAnalysisReport) {
    println!(
        "prpl graph analyze: nodes={} edges={} incidence={} csr={}ms total={}ms strategies={} findings={}",
        report.csr_nodes,
        report.csr_edges,
        report.csr_incidence,
        report.csr_build_ms,
        report.total_elapsed_ms,
        report.strategy_telemetry.len(),
        report.findings.len()
    );
    for domain in AnalysisDomain::ALL {
        let s = report
            .domain_summaries
            .get(domain.as_str())
            .cloned()
            .unwrap_or_default();
        println!(
            "  [{:<17}] total={:<3} critical={} high={} medium={} low={} info={}",
            domain.label(),
            s.total,
            s.critical,
            s.high,
            s.medium,
            s.low,
            s.info
        );
    }
    let st = &report.spec_traceability;
    println!(
        "  Spec Traceability: {}/{} requirements linked across {} specs ({}.{}%)",
        st.linked_requirements,
        st.total_requirements,
        st.total_specs,
        st.coverage_pct_x10 / 10,
        st.coverage_pct_x10 % 10
    );
    for f in &report.findings {
        println!(
            "  [{}][{}] {} :: {} -- {}",
            f.domain.label(),
            f.severity.as_str(),
            f.rule,
            f.subject,
            f.detail
        );
    }
}
