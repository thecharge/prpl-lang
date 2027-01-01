//! Built-in read-only SQL/HQL query CLI (`prpl graph query`).
//!
//! Usage:
//! `prpl graph query [--db <path>] [--views <dir>] [--file <query.sql>] [--json] [--limit <n>] "<SQL>"`

use prpl_constants::graph::{EXIT_COMPILE, EXIT_FAIL, EXIT_INTERNAL, EXIT_OK};
use prpl_diag::cli_message;
use prpl_query::query_cli::{QueryOptions, execute_query, format_table};
use prpl_query::{SqliteHyperGraph, default_repo_hypergraph_path};
use std::path::{Path, PathBuf};

struct QueryCliArgs {
    db_path: PathBuf,
    views_dir: Option<PathBuf>,
    file: Option<PathBuf>,
    limit: Option<usize>,
    json: bool,
    sql: Option<String>,
}

/// Entry point for `prpl graph query`.
pub(super) fn cmd_graph_query(root: &Path, args: &[String]) -> u8 {
    let parsed = match parse_query_args(root, args) {
        Ok(opts) => opts,
        Err(msg) => {
            eprintln!(cli_message!(graph_failed), "query", msg);
            return EXIT_COMPILE;
        }
    };
    let sql = match resolve_query_sql(&parsed) {
        Ok(sql) => sql,
        Err(msg) => {
            eprintln!(cli_message!(graph_failed), "query", msg);
            return EXIT_COMPILE;
        }
    };
    let store = match SqliteHyperGraph::open(&parsed.db_path) {
        Ok(store) => store,
        Err(err) => {
            eprintln!(cli_message!(graph_open), parsed.db_path.display(), err);
            return EXIT_INTERNAL;
        }
    };
    let opts = QueryOptions {
        views_dir: resolve_views_dir(parsed.views_dir),
        limit: parsed.limit,
        ..QueryOptions::default()
    };
    match execute_query(&store, &sql, &opts) {
        Ok(output) => {
            if parsed.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&output).unwrap_or_default()
                );
            } else {
                print!("{}", format_table(&output));
            }
            EXIT_OK
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "query", err);
            EXIT_FAIL
        }
    }
}

fn resolve_views_dir(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if explicit.is_some() {
        return explicit;
    }
    std::env::var(prpl_constants::env::QUERY_VIEWS_DIR)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

fn resolve_query_sql(parsed: &QueryCliArgs) -> Result<String, String> {
    if let Some(path) = &parsed.file {
        return std::fs::read_to_string(path).map_err(|e| {
            let msg = format!("failed to read query file '{}': {e}", path.display());
            msg
        });
    }
    if let Some(sql) = &parsed.sql {
        return Ok(sql.clone());
    }
    let msg = "missing SQL query (pass \"<SQL>\" or --file <query.sql>)".to_owned();
    Err(msg)
}

fn parse_query_args(root: &Path, args: &[String]) -> Result<QueryCliArgs, String> {
    let mut out = QueryCliArgs {
        db_path: default_repo_hypergraph_path(root),
        views_dir: None,
        file: None,
        limit: None,
        json: false,
        sql: None,
    };
    let mut i = 0usize;
    while i < args.len() {
        i += apply_query_arg(&mut out, args, i)?;
    }
    Ok(out)
}

fn apply_query_arg(out: &mut QueryCliArgs, args: &[String], i: usize) -> Result<usize, String> {
    let flag = args[i].as_str();
    let next = args.get(i + 1);
    match flag {
        "--db" => {
            out.db_path = PathBuf::from(require_value(flag, next)?);
            Ok(2)
        }
        "--views" => {
            out.views_dir = Some(PathBuf::from(require_value(flag, next)?));
            Ok(2)
        }
        "--file" => {
            out.file = Some(PathBuf::from(require_value(flag, next)?));
            Ok(2)
        }
        "--limit" => {
            let raw = require_value(flag, next)?;
            let Ok(n) = raw.parse::<usize>() else {
                let msg = format!("invalid --limit value '{raw}'");
                return Err(msg);
            };
            out.limit = Some(n.max(1));
            Ok(2)
        }
        "--json" => {
            out.json = true;
            Ok(1)
        }
        _ if flag.starts_with("--") => Err(format!(cli_message!(graph_unknown_flag), flag)),
        _ => {
            if out.sql.is_some() {
                let msg = "unexpected extra positional SQL argument".to_owned();
                return Err(msg);
            }
            out.sql = Some(flag.to_owned());
            Ok(1)
        }
    }
}

fn require_value<'a>(flag: &str, raw: Option<&'a String>) -> Result<&'a String, String> {
    match raw {
        Some(v) if !v.starts_with("--") => Ok(v),
        _ => Err(format!(cli_message!(graph_flag_value_missing), flag)),
    }
}
