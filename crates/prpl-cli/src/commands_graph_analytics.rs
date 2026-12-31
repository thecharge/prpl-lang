//! Analytics subcommands for `prpl graph`: `compact-check`, `export-gbdt-smt`, and `debt`
//! (`Tasks 4.7`, `4.8`, `4.9`).

use prpl_constants::graph::{EXIT_COMPILE, EXIT_INTERNAL, EXIT_OK};
use prpl_diag::cli_message;
use prpl_query::bidir_search::BidirSearchIndex;
use prpl_query::debt::{DebtAction, DebtMode, DebtThresholds, analyze_debt};
use prpl_query::gbdt_eval::GbdtEnsemble;
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::{SqliteHyperGraph, default_repo_hypergraph_path};
use serde_json::json;
use std::path::{Path, PathBuf};

/// Dispatch `prpl graph compact-check|export-gbdt-smt|debt`.
pub fn cmd_graph_analytics(sub: &str, root: &Path, args: &[String]) -> u8 {
    match sub {
        "compact-check" => run_compact_check(root, args),
        "export-gbdt-smt" => run_export_gbdt_smt(args),
        "debt" => run_debt(root, args),
        other => {
            eprintln!(cli_message!(graph_unknown), other);
            EXIT_COMPILE
        }
    }
}

fn run_compact_check(root: &Path, args: &[String]) -> u8 {
    let (db_path, json_mode, positional) = match parse_basic_flags(root, args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!(cli_message!(graph_failed), "compact-check", e);
            return EXIT_COMPILE;
        }
    };
    let store = match SqliteHyperGraph::open(&db_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(cli_message!(graph_open), db_path.display(), e);
            return EXIT_INTERNAL;
        }
    };
    let csr = match PackedCsrGraph::from_sqlite(&store) {
        Ok(c) => c,
        Err(e) => {
            eprintln!(cli_message!(graph_failed), "compact-check", e);
            return EXIT_INTERNAL;
        }
    };
    let index = BidirSearchIndex::from_packed_csr(&csr);
    let (src_ord, dst_ord) = resolve_endpoints(&csr, &positional);
    let res = index.shortest_path_bidir(src_ord, dst_ord);

    if json_mode {
        let payload = json!({
            "nodes": index.graph.node_count,
            "sccs": index.scc.scc_count,
            "src": src_ord,
            "dst": dst_ord,
            "reachable": res.reachable,
            "distance": res.distance,
            "witness_len": res.witness.len(),
            "expanded_nodes": res.expanded_nodes,
            "pruned_by_tier0": res.pruned_by_tier0,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    } else {
        println!(
            cli_message!(graph_compact_check_summary),
            index.graph.node_count,
            index.scc.scc_count,
            res.reachable,
            res.expanded_nodes,
            res.witness.len()
        );
    }
    EXIT_OK
}

fn run_export_gbdt_smt(args: &[String]) -> u8 {
    let mut out_path: Option<PathBuf> = None;
    let mut json_mode = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!(cli_message!(graph_flag_value_missing), args[i]);
                    return EXIT_COMPILE;
                };
                out_path = Some(PathBuf::from(val));
                i += 2;
            }
            "--json" => {
                json_mode = true;
                i += 1;
            }
            other => {
                eprintln!(cli_message!(graph_unknown_flag), other);
                return EXIT_COMPILE;
            }
        }
    }
    let ensemble = GbdtEnsemble::default_mutant_ranker();
    let smt = ensemble.export_qf_lia_smt();
    if let Some(path) = out_path {
        if let Err(e) = std::fs::write(&path, &smt) {
            eprintln!(cli_message!(write_path), path.display(), e);
            return EXIT_INTERNAL;
        }
        if json_mode {
            let payload = json!({
                "trees": ensemble.trees.len(),
                "features": ensemble.feature_count,
                "bytes": smt.len(),
                "path": path.display().to_string(),
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).unwrap_or_default()
            );
        } else {
            println!(
                cli_message!(graph_gbdt_smt_written),
                ensemble.trees.len(),
                smt.len(),
                path.display()
            );
        }
    } else if json_mode {
        let payload = json!({
            "trees": ensemble.trees.len(),
            "features": ensemble.feature_count,
            "smt": smt,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    } else {
        print!("{smt}");
    }
    EXIT_OK
}

struct DebtCliOpts {
    db_path: PathBuf,
    config_path: PathBuf,
    mode: DebtMode,
    json_mode: bool,
}

fn parse_debt_flags(root: &Path, args: &[String]) -> Result<DebtCliOpts, String> {
    let mut opts = DebtCliOpts {
        db_path: default_repo_hypergraph_path(root),
        config_path: root.join("pkg.toml"),
        mode: DebtMode::All,
        json_mode: false,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--split" => {
                opts.mode = DebtMode::Split;
                i += 1;
            }
            "--join" => {
                opts.mode = DebtMode::Join;
                i += 1;
            }
            "--json" => {
                opts.json_mode = true;
                i += 1;
            }
            "--db" => {
                let Some(val) = args.get(i + 1) else {
                    return Err(format!(cli_message!(graph_flag_value_missing), "--db"));
                };
                opts.db_path = PathBuf::from(val);
                i += 2;
            }
            "--config" => {
                let Some(val) = args.get(i + 1) else {
                    return Err(format!(cli_message!(graph_flag_value_missing), "--config"));
                };
                opts.config_path = PathBuf::from(val);
                i += 2;
            }
            other => return Err(format!(cli_message!(graph_unknown_flag), other)),
        }
    }
    Ok(opts)
}

fn render_debt_report(report: &prpl_query::debt::DebtReport, json_mode: bool) {
    if json_mode {
        println!(
            "{}",
            serde_json::to_string_pretty(report).unwrap_or_default()
        );
        return;
    }
    let mode_str = match report.mode {
        DebtMode::All => "all",
        DebtMode::Split => "split",
        DebtMode::Join => "join",
    };
    println!(
        cli_message!(graph_debt_summary),
        mode_str,
        report.recommendations.len(),
        report.split_count,
        report.join_count
    );
    for rec in &report.recommendations {
        let tag = match rec.action {
            DebtAction::Split => "SPLIT",
            DebtAction::Join => "JOIN",
        };
        println!(
            cli_message!(graph_debt_row),
            tag,
            rec.subject,
            rec.metrics.modularity_gain,
            rec.metrics.conductance,
            rec.metrics.closure_bloat,
            rec.metrics.domain_mixing,
            rec.metrics.cut_ratio,
            rec.rationale
        );
    }
}

fn run_debt(root: &Path, args: &[String]) -> u8 {
    let opts = match parse_debt_flags(root, args) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!(cli_message!(graph_failed), "debt", msg);
            return EXIT_COMPILE;
        }
    };
    let thresholds = match load_debt_thresholds(&opts.config_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!(cli_message!(graph_failed), "debt", e);
            return EXIT_COMPILE;
        }
    };
    let store = match SqliteHyperGraph::open(&opts.db_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(cli_message!(graph_open), opts.db_path.display(), e);
            return EXIT_INTERNAL;
        }
    };
    let csr = match PackedCsrGraph::from_sqlite(&store) {
        Ok(c) => c,
        Err(e) => {
            eprintln!(cli_message!(graph_failed), "debt", e);
            return EXIT_INTERNAL;
        }
    };
    let report = analyze_debt(&csr, &thresholds, opts.mode);
    render_debt_report(&report, opts.json_mode);
    EXIT_OK
}

fn load_debt_thresholds(config_path: &Path) -> std::io::Result<DebtThresholds> {
    if !config_path.exists() {
        return Ok(DebtThresholds::default());
    }
    let raw = std::fs::read_to_string(config_path)?;
    DebtThresholds::from_manifest_toml(&raw)
}

fn parse_basic_flags(root: &Path, args: &[String]) -> Result<(PathBuf, bool, Vec<String>), String> {
    let mut db_path = default_repo_hypergraph_path(root);
    let mut json_mode = false;
    let mut positional = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                let Some(val) = args.get(i + 1) else {
                    return Err(format!(cli_message!(graph_flag_value_missing), "--db"));
                };
                db_path = PathBuf::from(val);
                i += 2;
            }
            "--json" => {
                json_mode = true;
                i += 1;
            }
            other if other.starts_with("--") => {
                return Err(format!(cli_message!(graph_unknown_flag), other));
            }
            other => {
                positional.push(other.to_string());
                i += 1;
            }
        }
    }
    Ok((db_path, json_mode, positional))
}

fn resolve_endpoints(csr: &PackedCsrGraph, positional: &[String]) -> (u32, u32) {
    if positional.len() >= 2 {
        let s = csr
            .key_to_node_ord
            .get(&positional[0])
            .copied()
            .or_else(|| positional[0].parse().ok())
            .unwrap_or(0);
        let d = csr
            .key_to_node_ord
            .get(&positional[1])
            .copied()
            .or_else(|| positional[1].parse().ok())
            .unwrap_or(0);
        return (s, d);
    }
    let last = u32::try_from(csr.node_ids.len().saturating_sub(1)).unwrap_or(0);
    (0, last)
}
