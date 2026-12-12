//! Compliance, taint, security, `@gpu` purity, `@idempotent`, and `prpl ast --json`
//! passes (`E016`–`E019`, `E021`, `E022`, `E035`, `E036`, `S-CMP-1..6`, `S-SEC-1..5`, `S-TOOL-3`).

mod gpu;
mod metrics;
mod security;

use prpl_diag::Diagnostic;
use prpl_pkg::ComplianceConfig;
use prpl_syntax::ast::{Expr, Item, Program};
use serde::Serialize;
use std::collections::BTreeMap;

/// Structured metadata emitted for `prpl ast --json` (`S-TOOL-3`).
#[derive(Debug, Clone, Serialize)]
pub struct AstMetadata {
    /// Source filename.
    pub file: String,
    /// Declared functions with metrics and decorators.
    pub functions: Vec<FnMetadata>,
    /// Declared type and enum names.
    pub types: Vec<String>,
    /// Recorded escape-hatch decorators and mandatory reasons.
    pub escape_hatches: Vec<EscapeHatchRecord>,
}

/// A single mutation site inside a function for `prpl ast --json`.
#[derive(Debug, Clone, Serialize)]
pub struct MutationRecord {
    /// 1-based source line.
    pub line: usize,
    /// Mutation kind (`"declare"`, `"assign"`, `"mut input"`).
    pub kind: String,
    /// Target variable name.
    pub name: String,
}

/// A taint source or sink call site for `prpl ast --json`.
#[derive(Debug, Clone, Serialize)]
pub struct TaintCallSite {
    /// 1-based source line.
    pub line: usize,
    /// Dotted call name such as `"http.get"`.
    pub call: String,
}

/// Taint summary for one function in `prpl ast --json`.
#[derive(Debug, Clone, Serialize)]
pub struct FnTaintMeta {
    /// Taint sources invoked inside this function.
    pub sources: Vec<TaintCallSite>,
    /// Taint sinks invoked inside this function.
    pub sinks: Vec<TaintCallSite>,
}

/// Function metrics and annotations inside `prpl ast --json`.
#[derive(Debug, Clone, Serialize)]
pub struct FnMetadata {
    /// Function name.
    pub name: String,
    /// 1-based start line.
    pub line: usize,
    /// Line count (`end_line - line + 1`).
    pub lines: usize,
    /// Cyclomatic complexity (`1 + decision points`).
    pub complexity: usize,
    /// Maximum control-flow nesting depth.
    pub max_nesting: usize,
    /// True if the function may wait on IO, timers, or board operations (`S-EXE-3`).
    pub waits: bool,
    /// Recorded mutation sites inside the function.
    pub mutations: Vec<MutationRecord>,
    /// Taint sources and sinks invoked inside the function.
    pub taint: FnTaintMeta,
    /// Decorator names attached to the function.
    pub decorators: Vec<String>,
    /// Whether marked `export`.
    pub exported: bool,
}

/// Recorded escape hatch (`@allow_mutation`, `@allow_unsafe`, `@ignore_metric`).
#[derive(Debug, Clone, Serialize)]
pub struct EscapeHatchRecord {
    /// Decorator name.
    pub kind: String,
    /// 1-based source line.
    pub line: usize,
    /// Mandatory plain-English reason string.
    pub reason: String,
}

/// Run all security, taint, compliance, `@gpu` purity, and `@idempotent` checks.
pub fn check_compliance_and_security(
    program: &Program,
    cfg: &ComplianceConfig,
    file: &str,
) -> (AstMetadata, Vec<Diagnostic>) {
    check_compliance_and_security_at_level(program, cfg, 2, file)
}

/// Run compliance, level-gate defaults, mutation gate (`E018`), `extern fn` gate (`E015`),
/// escape-hatch budget (`E019`), complexity (`E017`), and interprocedural taint (`E016`).
pub fn check_compliance_and_security_at_level(
    program: &Program,
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
) -> (AstMetadata, Vec<Diagnostic>) {
    let eff = effective_compliance(cfg, level);
    let mut diags = Vec::new();
    let (fn_metas, types, hatches) =
        metrics::inspect_program_items(program, &eff, level, file, &mut diags);

    // Program-wide exhaustive @gpu purity & gpu.run target validation (E022, S-L3-5, S-L3-6).
    gpu::check_program_gpu_rules(program, file, &mut diags);

    check_escape_hatch_budget(&hatches, eff.max_escape_hatches, file, &mut diags);

    diags.extend(security::run_security_and_taint_passes(program, &eff, file));

    let meta = AstMetadata {
        file: file.to_owned(),
        functions: fn_metas,
        types,
        escape_hatches: hatches,
    };
    (meta, diags)
}

fn check_escape_hatch_budget(
    hatches: &[EscapeHatchRecord],
    max_escape_hatches: usize,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if hatches.len() > max_escape_hatches {
        diags.push(Diagnostic::error(
            "E019",
            file,
            hatches[max_escape_hatches].line,
            format!(
                "package uses {} escape hatches (limit {max_escape_hatches})",
                hatches.len(),
            ),
            "Escape hatches are strictly budgeted per package.",
            "Remove unnecessary escape hatches or refactor the flagged code.",
        ));
    }
}

fn effective_compliance(cfg: &ComplianceConfig, level: u8) -> ComplianceConfig {
    let def = ComplianceConfig::default();
    let mut out = cfg.clone();
    match level {
        1 => {
            if out.max_fn_lines == def.max_fn_lines {
                out.max_fn_lines = usize::MAX;
            }
            if out.max_complexity == def.max_complexity {
                out.max_complexity = usize::MAX;
            }
            if out.max_nesting == def.max_nesting {
                out.max_nesting = usize::MAX;
            }
            if out.max_file_lines == def.max_file_lines {
                out.max_file_lines = usize::MAX;
            }
            if out.max_params == def.max_params {
                out.max_params = usize::MAX;
            }
            if out.max_escape_hatches == def.max_escape_hatches {
                out.max_escape_hatches = usize::MAX;
            }
            if out.taint == def.taint {
                "warn".clone_into(&mut out.taint);
            }
        }
        3 => {
            if out.max_fn_lines == def.max_fn_lines {
                out.max_fn_lines = 50;
            }
            if out.max_complexity == def.max_complexity {
                out.max_complexity = 10;
            }
            if out.max_nesting == def.max_nesting {
                out.max_nesting = 3;
            }
            if out.max_escape_hatches == def.max_escape_hatches {
                out.max_escape_hatches = 3;
            }
        }
        _ => {}
    }
    out
}

/// Enforce source-level compliance gates: `max_file_lines` (`E017`) and
/// canonical formatting (`compliance.format = "error" | "warn"`).
pub fn check_source_compliance(
    src: &str,
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
) -> Vec<Diagnostic> {
    let eff = effective_compliance(cfg, level);
    let mut diags = Vec::new();
    let line_count = src.lines().count();
    if line_count > eff.max_file_lines {
        diags.push(Diagnostic::error(
            "E017",
            file,
            eff.max_file_lines.saturating_add(1),
            format!("file has {line_count} lines (max {})", eff.max_file_lines),
            "Keep source files focused and under the line limit.",
            "Split this file into smaller modules.",
        ));
    }
    if matches!(eff.format.as_str(), "error" | "warn") && !prpl_syntax::is_canonical(src) {
        let diag = if eff.format == "error" {
            Diagnostic::error(
                "E017",
                file,
                1,
                "source file is not canonically formatted",
                "Project [compliance] sets format = \"error\".",
                "Run `prpl fmt` to format this file.",
            )
        } else {
            Diagnostic::warning(
                "W001",
                file,
                1,
                "source file is not canonically formatted",
                "Project [compliance] sets format = \"warn\".",
                "Run `prpl fmt` to format this file.",
            )
        };
        diags.push(diag);
    }
    diags
}

/// Serialize [`AstMetadata`] as canonical pretty JSON (`prpl ast --json`, `S-TOOL-3`).
pub fn ast_metadata_to_json(meta: &AstMetadata) -> String {
    serde_json::to_string_pretty(meta).unwrap_or_else(|_| "{}".to_owned())
}

/// Extract a dotted call path like `"db.query"` or `"read"` from a callee expression.
pub fn callee_dotted_name(callee: &Expr) -> Option<String> {
    match callee {
        Expr::Ident { name, .. } => Some(name.clone()),
        Expr::Field { value, field, .. } => {
            callee_dotted_name(value).map(|base| format!("{base}.{field}"))
        }
        _ => None,
    }
}

/// Map of function name -> metrics, useful for callers inspecting complexity.
pub fn summarize_metrics(meta: &AstMetadata) -> BTreeMap<String, (usize, usize, usize)> {
    meta.functions
        .iter()
        .map(|f| (f.name.clone(), (f.lines, f.complexity, f.max_nesting)))
        .collect()
}

pub(super) fn unwrap_export(item: &Item) -> &Item {
    match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    }
}
