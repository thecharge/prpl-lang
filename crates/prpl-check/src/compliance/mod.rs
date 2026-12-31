//! Compliance, taint, security, `@gpu` purity, `@idempotent`, and `prpl ast --json`
//! passes (`E016`–`E019`, `E021`, `E022`, `E035`, `E036`, `S-CMP-1..6`, `S-SEC-1..5`, `S-TOOL-3`).

mod gpu;
/// Built-in complexity, Halstead, Maintainability Index, and SQALE technical debt metrics.
pub mod metrics;
/// Cognitive complexity, Halstead, Maintainability Index, and SQALE technical debt engine.
pub mod quality_engine;
mod source_secrets;
pub use quality_engine::{
    FunctionQualityMetrics, HalsteadMetrics, ProgramQualityMetrics, SqaleDebt,
    analyze_program_quality, compute_cognitive_complexity, compute_halstead,
    compute_maintainability_index, compute_sqale_debt,
};
pub use source_secrets::source_has_secret;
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
    /// Pattern names and byte ranges when requested by an AST consumer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<prpl_syntax::parser::PatternBinding>,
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
    check_compliance_with_policy(program, &cfg.legacy_at_level(level), level, file)
}

/// Check a program with the exact settings resolved from its package and level.
pub fn check_compliance_with_policy(
    program: &Program,
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
) -> (AstMetadata, Vec<Diagnostic>) {
    let (meta, mut diags) = check_declarations(program, cfg, level, file);
    check_escape_hatch_budget(
        &meta.escape_hatches,
        cfg.max_escape_hatches,
        file,
        &mut diags,
    );
    diags.extend(check_linked_security(program, cfg, file));
    (meta, diags)
}

/// Check declarations using the policy of their source package.
pub fn check_declarations(
    program: &Program,
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
) -> (AstMetadata, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let (fn_metas, types, hatches) =
        metrics::inspect_program_items(program, cfg, level, file, &mut diags);
    let meta = AstMetadata {
        file: file.to_owned(),
        bindings: Vec::new(),
        functions: fn_metas,
        types,
        escape_hatches: hatches,
    };
    (meta, diags)
}

/// Check GPU targets and taint propagation after linking the full package graph.
pub fn check_linked_security(
    program: &Program,
    cfg: &ComplianceConfig,
    file: &str,
) -> Vec<Diagnostic> {
    check_security_with_sources(program, cfg, prpl_syntax::origins::Sources::single(file))
}

/// Preserve ownership of linked declarations while following calls across files.
pub fn check_security_with_sources(
    program: &Program,
    cfg: &ComplianceConfig,
    sources: prpl_syntax::origins::Sources<'_>,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    gpu::check_program_gpu_rules(program, sources.entry, &mut diags);
    diags.extend(security::run_security_and_taint_passes(
        program, cfg, sources,
    ));
    diags
}

fn check_escape_hatch_budget(
    hatches: &[EscapeHatchRecord],
    max_escape_hatches: usize,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let mut mutation_hatches = Vec::new();
    let mut unsafe_hatches = Vec::new();
    for h in hatches {
        if h.kind == "allow_mutation" {
            mutation_hatches.push(h);
        } else {
            unsafe_hatches.push(h);
        }
    }
    for bucket in [&unsafe_hatches, &mutation_hatches] {
        if bucket.len() > max_escape_hatches {
            diags.push(prpl_diag::compliance::escape_limit(
                file,
                bucket[max_escape_hatches].line,
                bucket.len(),
                max_escape_hatches,
            ));
        }
    }
}

/// Check the physical source against the resolved per-file budget.
pub fn file_length_diagnostic(src: &str, cfg: &ComplianceConfig, file: &str) -> Option<Diagnostic> {
    let count = src.lines().count();
    (count > cfg.max_file_lines).then(|| {
        prpl_diag::compliance::file_length(
            file,
            cfg.max_file_lines.saturating_add(1),
            count,
            cfg.max_file_lines,
        )
    })
}

/// Enforce source-level compliance gates: `max_file_lines` (`E017`) and
/// canonical formatting (`compliance.format = "error" | "warn"`).
pub fn check_source_compliance(
    src: &str,
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
) -> Vec<Diagnostic> {
    let policy = cfg.legacy_at_level(level);
    let mut diags: Vec<_> = file_length_diagnostic(src, &policy, file)
        .into_iter()
        .collect();
    if matches!(cfg.format.as_str(), "error" | "warn") && !prpl_syntax::is_canonical(src) {
        let diag = if cfg.format == "error" {
            prpl_diag::compliance::canonical_format(file, 1)
        } else {
            prpl_diag::compliance::canonical_format_warning(file, 1)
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
