//! CLI handler for `prpl graph migrate`, `export`, `import`, `inspect-snapshot`, and `test-crates`.

use prpl_constants::graph::{EXIT_COMPILE, EXIT_FAIL, EXIT_OK};
use prpl_diag::cli_message;
use prpl_query::crate_test_cache::{CrateTestCacheConfig, CrateTestReport, run_cached_crate_tests};
use prpl_query::mutate_engine::{changed_crates_since, resolve_base_rev};
use prpl_query::sqlite_store::migrations::{MigrationReport, migrate_db_at};
use prpl_query::sqlite_store::snapshot::{
    SnapshotMetadata, export_snapshot_at, import_snapshot_at, inspect_snapshot,
};
use prpl_query::{SqliteHyperGraph, default_repo_hypergraph_path, rustc_version_digest};
use std::path::{Path, PathBuf};

const SUB_MIGRATE: &str = "migrate";
const SUB_EXPORT: &str = "export";
const SUB_IMPORT: &str = "import";
const SUB_INSPECT: &str = "inspect-snapshot";
const SUB_TEST_CRATES: &str = "test-crates";

const FLAG_JSON: &str = "--json";
const FLAG_DB: &str = "--db";
const FLAG_CRATE: &str = "--crate";
const FLAG_ALL: &str = "--all";
const FLAG_NEXTEST: &str = "--nextest";
const CRATES_DIR: &str = "crates";
const CARGO_TOML_NAME: &str = "Cargo.toml";
const FLAG_PREFIX: &str = "--";

const INITIAL_ARG_INDEX: usize = 0;
const NEXT_ARG_OFFSET: usize = 1;
const SINGLE_ARG_STEP: usize = 1;
const FLAG_VALUE_STEP: usize = 2;

struct MigrateCliOpts {
    db_path: PathBuf,
    snapshot_path: Option<PathBuf>,
    crates: Vec<String>,
    all_crates: bool,
    prefer_nextest: bool,
    json: bool,
}

/// Entry point for `prpl graph receipt <compute-key|verify> <input> [expected]`.
pub(crate) fn cmd_graph_receipt(args: &[String]) -> u8 {
    let arg_slices: Vec<&str> = args.iter().map(String::as_str).collect();
    let outcome = match arg_slices.as_slice() {
        ["compute-key", input] => prpl_query::evidence::compute_receipt_key_from_input(input),
        ["verify", input, rest @ ..] => {
            prpl_query::evidence::verify_receipt_input(input, rest.first().copied())
        }
        _ => {
            eprintln!(cli_message!(graph_usage));
            return EXIT_COMPILE;
        }
    };
    match outcome {
        Ok(key) => {
            println!("{key}");
            EXIT_OK
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), "receipt", err);
            EXIT_FAIL
        }
    }
}

/// Entry point for `prpl graph <migrate|export|import|inspect-snapshot|test-crates> [args...]`.
pub(crate) fn cmd_graph_migrate(sub: &str, root: &Path, args: &[String]) -> u8 {
    let opts = match parse_opts(root, args) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!(cli_message!(graph_failed), sub, msg);
            return EXIT_COMPILE;
        }
    };
    match sub {
        SUB_MIGRATE => run_migrate(&opts),
        SUB_EXPORT => run_export(&opts),
        SUB_IMPORT => run_import(&opts),
        SUB_INSPECT => run_inspect(&opts),
        SUB_TEST_CRATES => run_test_crates(root, &opts),
        other => {
            eprintln!(cli_message!(graph_unknown), other);
            EXIT_COMPILE
        }
    }
}

fn parse_opts(root: &Path, args: &[String]) -> Result<MigrateCliOpts, String> {
    let mut opts = MigrateCliOpts {
        db_path: default_repo_hypergraph_path(root),
        snapshot_path: None,
        crates: Vec::new(),
        all_crates: false,
        prefer_nextest: false,
        json: false,
    };
    let mut i = INITIAL_ARG_INDEX;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            FLAG_JSON => {
                opts.json = true;
                i += SINGLE_ARG_STEP;
            }
            FLAG_NEXTEST => {
                opts.prefer_nextest = true;
                i += SINGLE_ARG_STEP;
            }
            FLAG_ALL => {
                opts.all_crates = true;
                i += SINGLE_ARG_STEP;
            }
            FLAG_DB => {
                let val = require_val(arg, args.get(i + NEXT_ARG_OFFSET))?;
                opts.db_path = PathBuf::from(val);
                i += FLAG_VALUE_STEP;
            }
            FLAG_CRATE => {
                let val = require_val(arg, args.get(i + NEXT_ARG_OFFSET))?;
                opts.crates.push(val.to_string());
                i += FLAG_VALUE_STEP;
            }
            flag if flag.starts_with(FLAG_PREFIX) => {
                return Err(format!(cli_message!(graph_unknown_flag), flag));
            }
            positional => {
                if opts.snapshot_path.is_some() {
                    return Err(format!(cli_message!(graph_unknown_flag), positional));
                }
                opts.snapshot_path = Some(PathBuf::from(positional));
                i += SINGLE_ARG_STEP;
            }
        }
    }
    Ok(opts)
}

fn require_val<'a>(flag: &str, raw: Option<&'a String>) -> Result<&'a str, String> {
    match raw {
        Some(v) if !v.starts_with(FLAG_PREFIX) => Ok(v.as_str()),
        _ => Err(format!(cli_message!(graph_flag_value_missing), flag)),
    }
}

fn run_migrate(opts: &MigrateCliOpts) -> u8 {
    match migrate_db_at(&opts.db_path) {
        Ok(report) => {
            print_migration_report(&report, opts.json);
            EXIT_OK
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), SUB_MIGRATE, err);
            EXIT_FAIL
        }
    }
}

fn run_export(opts: &MigrateCliOpts) -> u8 {
    let Some(out_path) = opts.snapshot_path.as_deref() else {
        eprintln!(cli_message!(graph_usage));
        return EXIT_COMPILE;
    };
    match export_snapshot_at(&opts.db_path, out_path) {
        Ok(meta) => {
            print_snapshot_meta(SUB_EXPORT, &meta, opts.json);
            EXIT_OK
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), SUB_EXPORT, err);
            EXIT_FAIL
        }
    }
}

fn run_import(opts: &MigrateCliOpts) -> u8 {
    let Some(in_path) = opts.snapshot_path.as_deref() else {
        eprintln!(cli_message!(graph_usage));
        return EXIT_COMPILE;
    };
    match import_snapshot_at(&opts.db_path, in_path) {
        Ok(meta) => {
            print_snapshot_meta(SUB_IMPORT, &meta, opts.json);
            EXIT_OK
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), SUB_IMPORT, err);
            EXIT_FAIL
        }
    }
}

fn run_inspect(opts: &MigrateCliOpts) -> u8 {
    let Some(in_path) = opts.snapshot_path.as_deref() else {
        eprintln!(cli_message!(graph_usage));
        return EXIT_COMPILE;
    };
    match inspect_snapshot(in_path) {
        Ok(meta) => {
            print_snapshot_meta(SUB_INSPECT, &meta, opts.json);
            EXIT_OK
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), SUB_INSPECT, err);
            EXIT_FAIL
        }
    }
}

fn print_migration_report(report: &MigrationReport, json: bool) {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(report).unwrap_or_default()
        );
        return;
    }
    println!(
        "prpl graph migrate: v{} -> v{} lang={} applied={} clean_sheet={}",
        report.from_version,
        report.to_version,
        report.lang_version,
        report.applied.len(),
        report.clean_sheet
    );
}

fn print_snapshot_meta(verb: &str, meta: &SnapshotMetadata, json: bool) {
    if json {
        println!("{}", serde_json::to_string_pretty(meta).unwrap_or_default());
        return;
    }
    println!(
        "prpl graph {verb}: fmt=v{} schema=v{} lang={} nodes={} edges={} incidence={} payload={}B sha256={}",
        meta.format_version,
        meta.schema_version,
        meta.lang_version,
        meta.node_count,
        meta.edge_count,
        meta.incidence_count,
        meta.payload_len,
        meta.sha256_hex
    );
}

fn run_test_crates(root: &Path, opts: &MigrateCliOpts) -> u8 {
    let store = match SqliteHyperGraph::open(&opts.db_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!(cli_message!(graph_failed), SUB_TEST_CRATES, err);
            return EXIT_FAIL;
        }
    };
    let crates = if opts.all_crates {
        match discover_all_workspace_crates(root) {
            Ok(list) => list,
            Err(err) => {
                eprintln!(cli_message!(graph_failed), SUB_TEST_CRATES, err);
                return EXIT_FAIL;
            }
        }
    } else if opts.crates.is_empty() {
        let base_rev = resolve_base_rev(root);
        match changed_crates_since(root, &base_rev) {
            Ok(list) => list,
            Err(err) => {
                eprintln!(cli_message!(graph_failed), SUB_TEST_CRATES, err);
                return EXIT_FAIL;
            }
        }
    } else {
        opts.crates.clone()
    };
    let cfg = CrateTestCacheConfig {
        prefer_nextest: opts.prefer_nextest,
        ..CrateTestCacheConfig::default()
    };
    match run_cached_crate_tests(&store, root, &crates, rustc_version_digest(), &cfg) {
        Ok(report) => {
            print_crate_test_report(&report, opts.json);
            if report.passed { EXIT_OK } else { EXIT_FAIL }
        }
        Err(err) => {
            eprintln!(cli_message!(graph_failed), SUB_TEST_CRATES, err);
            EXIT_FAIL
        }
    }
}

fn print_crate_test_report(report: &CrateTestReport, json: bool) {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(report).unwrap_or_default()
        );
        return;
    }
    println!(
        "prpl graph test-crates: passed={} cached={} executed={} elapsed_ms={}",
        report.passed, report.cached_hits, report.executed, report.elapsed_ms
    );
}

fn discover_all_workspace_crates(root: &Path) -> std::io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(root.join(CRATES_DIR))? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir()
            && path.join(CARGO_TOML_NAME).is_file()
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            names.push(name.to_string());
        }
    }
    names.sort();
    Ok(names)
}
