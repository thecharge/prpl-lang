//! Safe mechanical auto-fix codemod hook (`prpl graph fix`, Task 3.12).
//!
//! Applies deterministic mechanical rewrites for hypergraph-detected security/hygiene sinks
//! (such as C11 `strcpy(dst, src)` -> bounded `memcpy` and unsafe JS `document.write`/`innerHTML`
//! sinks), supporting `--dry-run`, `--json`, and fail-closed post-fix verification.

use prpl_constants::graph::{EXIT_COMPILE, EXIT_FAIL, EXIT_OK};
use prpl_diag::{cli_message, error_text};
use prpl_query::{SqliteHyperGraph, default_repo_hypergraph_path};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// One mechanical rewrite applied (or proposed under `--dry-run`) by `prpl graph fix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphFixEdit {
    /// Target file path.
    pub file: String,
    /// 1-indexed line number of the rewritten statement.
    pub line: usize,
    /// Codemod rule identifier (`c11_strcpy_to_bounded_memcpy`, `js_document_write`, `js_inner_html`).
    pub rule: String,
    /// Original line text.
    pub before: String,
    /// Rewritten line text.
    pub after: String,
}

/// Aggregate result of a `prpl graph fix` invocation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphFixReport {
    /// Whether `--dry-run` prevented writing edits to disk.
    pub dry_run: bool,
    /// Number of candidate files scanned.
    pub files_scanned: usize,
    /// Number of files modified (or that would be modified under `--dry-run`).
    pub files_changed: usize,
    /// Individual mechanical rewrites applied or proposed.
    pub edits: Vec<GraphFixEdit>,
    /// True when post-fix verification confirmed zero remaining targeted sinks.
    pub verified: bool,
    /// Remaining targeted sink locations if verification failed.
    pub remaining_sinks: Vec<String>,
}

impl GraphFixReport {
    fn to_json_value(&self) -> serde_json::Value {
        let edits: Vec<serde_json::Value> = self
            .edits
            .iter()
            .map(|e| {
                serde_json::json!({
                    "file": e.file,
                    "line": e.line,
                    "rule": e.rule,
                    "before": e.before,
                    "after": e.after,
                })
            })
            .collect();
        serde_json::json!({
            "dry_run": self.dry_run,
            "files_scanned": self.files_scanned,
            "files_changed": self.files_changed,
            "edits": edits,
            "verified": self.verified,
            "remaining_sinks": self.remaining_sinks,
        })
    }
}

struct FixOpts {
    db_path: PathBuf,
    dry_run: bool,
    json: bool,
    targets: Vec<PathBuf>,
}

/// Entry point for `prpl graph fix [--db PATH] [--dry-run] [--json] [TARGET...]`.
pub fn cmd_graph_fix(root: &Path, args: &[String]) -> u8 {
    let opts = match parse_fix_opts(root, args) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!(cli_message!(graph_fix_error), msg);
            return EXIT_COMPILE;
        }
    };
    let files = match collect_target_files(root, &opts) {
        Ok(f) => f,
        Err(msg) => {
            eprintln!(cli_message!(graph_fix_error), msg);
            return EXIT_FAIL;
        }
    };
    let report = match run_codemods(&files, opts.dry_run) {
        Ok(r) => r,
        Err(msg) => {
            eprintln!(cli_message!(graph_fix_error), msg);
            return EXIT_FAIL;
        }
    };
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report.to_json_value()).unwrap_or_default()
        );
    } else {
        let mode = if report.dry_run { "dry-run" } else { "applied" };
        println!(
            "prpl graph fix ({mode}): scanned {} files, {} edits in {} files, verified={}",
            report.files_scanned,
            report.edits.len(),
            report.files_changed,
            report.verified
        );
    }
    if report.verified || report.dry_run {
        EXIT_OK
    } else {
        EXIT_FAIL
    }
}

fn parse_fix_opts(root: &Path, args: &[String]) -> Result<FixOpts, String> {
    let mut opts = FixOpts {
        db_path: default_repo_hypergraph_path(root),
        dry_run: false,
        json: false,
        targets: Vec::new(),
    };
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--dry-run" => {
                opts.dry_run = true;
                i += 1;
            }
            "--json" => {
                opts.json = true;
                i += 1;
            }
            "--db" => {
                let Some(val) = args.get(i + 1) else {
                    return Err(error_text!(graph_fix_missing_db).to_owned());
                };
                opts.db_path = PathBuf::from(val);
                i += 2;
            }
            other if other.starts_with("--") => {
                return Err(format!(error_text!(graph_fix_unknown_flag), other));
            }
            path => {
                opts.targets.push(PathBuf::from(path));
                i += 1;
            }
        }
    }
    Ok(opts)
}

fn collect_target_files(root: &Path, opts: &FixOpts) -> Result<Vec<PathBuf>, String> {
    let mut out = BTreeSet::new();
    if !opts.targets.is_empty() {
        for raw in &opts.targets {
            let path = if raw.is_absolute() {
                raw.clone()
            } else {
                root.join(raw)
            };
            if path.is_file() {
                out.insert(path);
            } else if path.is_dir() {
                collect_dir_fixable(&path, &mut out);
            } else {
                return Err(format!(
                    error_text!(graph_fix_missing_target),
                    path.display()
                ));
            }
        }
        return Ok(out.into_iter().collect());
    }
    if opts.db_path.is_file() {
        let store = SqliteHyperGraph::open(&opts.db_path)
            .map_err(|e| format!(error_text!(graph_fix_open_db), opts.db_path.display(), e))?;
        if let Ok(rel_files) = store.query_sink_files() {
            for rel in rel_files {
                let full = root.join(rel);
                if full.is_file() && is_fixable_ext(&full) {
                    out.insert(full);
                }
            }
        }
    }
    Ok(out.into_iter().collect())
}

fn collect_dir_fixable(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_dir_fixable(&path, out);
        } else if path.is_file() && is_fixable_ext(&path) {
            out.insert(path);
        }
    }
}

fn is_fixable_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| matches!(ext, "c" | "h" | "js" | "mjs" | "ts"))
}

fn run_codemods(files: &[PathBuf], dry_run: bool) -> Result<GraphFixReport, String> {
    let mut report = GraphFixReport {
        dry_run,
        files_scanned: files.len(),
        verified: true,
        ..GraphFixReport::default()
    };

    for path in files {
        let src = std::fs::read_to_string(path)
            .map_err(|e| format!(error_text!(graph_fix_read_file), path.display(), e))?;
        let is_c = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| matches!(ext, "c" | "h"));
        let (rewritten, file_edits) = rewrite_source(&path.display().to_string(), &src, is_c);
        if !file_edits.is_empty() {
            report.files_changed += 1;
            report.edits.extend(file_edits);
            if !dry_run {
                std::fs::write(path, &rewritten)
                    .map_err(|e| format!(error_text!(graph_fix_write_file), path.display(), e))?;
            }
        }
        let check_src = if dry_run { &src } else { &rewritten };
        if !dry_run {
            verify_no_remaining_sinks(path, check_src, is_c, &mut report.remaining_sinks);
        }
    }
    report.verified = report.remaining_sinks.is_empty();
    Ok(report)
}

fn rewrite_source(file_label: &str, src: &str, is_c: bool) -> (String, Vec<GraphFixEdit>) {
    let mut out_lines = Vec::new();
    let mut edits = Vec::new();
    let trailing_newline = src.ends_with('\n');

    for (idx, line) in src.lines().enumerate() {
        let rewritten = if is_c {
            rewrite_c_strcpy(line)
        } else {
            rewrite_js_sink(line)
        };
        if let Some((rule, new_line)) = rewritten {
            edits.push(GraphFixEdit {
                file: file_label.to_string(),
                line: idx + 1,
                rule: rule.to_string(),
                before: line.to_string(),
                after: new_line.clone(),
            });
            out_lines.push(new_line);
        } else {
            out_lines.push(line.to_string());
        }
    }
    let mut joined = out_lines.join("\n");
    if trailing_newline {
        joined.push('\n');
    }
    (joined, edits)
}

fn rewrite_c_strcpy(line: &str) -> Option<(&'static str, String)> {
    let trimmed = line.trim();
    if trimmed.starts_with("//") || trimmed.starts_with("/*") {
        return None;
    }
    let pos = line.find("strcpy(")?;
    let indent = &line[..pos];
    if !indent.trim().is_empty() {
        return None;
    }
    let rest = &line[pos + "strcpy(".len()..];
    let close = rest.rfind(");")?;
    let args = &rest[..close];
    let (dst, src) = args.split_once(',')?;
    let dst = dst.trim();
    let src = src.trim();
    if dst.is_empty() || src.is_empty() || src.contains(',') {
        return None;
    }
    let replacement = format!(
        "{indent}{{ size_t _prpl_n = strlen({src}); if (_prpl_n < sizeof({dst})) {{ memcpy({dst}, {src}, _prpl_n + 1); }} }}"
    );
    Some(("c11_strcpy_to_bounded_memcpy", replacement))
}

fn rewrite_js_sink(line: &str) -> Option<(&'static str, String)> {
    let trimmed = line.trim();
    if trimmed.starts_with("//") || trimmed.starts_with("/*") {
        return None;
    }
    if let Some(pos) = line.find("document.write(") {
        let indent = &line[..pos];
        let rest = &line[pos + "document.write(".len()..];
        if let Some(close) = rest.rfind(");") {
            let arg = rest[..close].trim();
            let replacement =
                format!("{indent}document.body.append(document.createTextNode(String({arg})));");
            return Some(("js_document_write", replacement));
        }
    }
    if let Some(pos) = line.find(".innerHTML = ") {
        let before = &line[..pos];
        let after = &line[pos + ".innerHTML = ".len()..];
        let replacement = format!("{before}.textContent = {after}");
        return Some(("js_inner_html", replacement));
    }
    None
}

fn verify_no_remaining_sinks(path: &Path, src: &str, is_c: bool, remaining: &mut Vec<String>) {
    for (idx, line) in src.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") {
            continue;
        }
        let has_sink = if is_c {
            trimmed.contains("strcpy(")
        } else {
            trimmed.contains("document.write(") || trimmed.contains(".innerHTML = ")
        };
        if has_sink {
            remaining.push(format!("{}:{}", path.display(), idx + 1));
        }
    }
}
