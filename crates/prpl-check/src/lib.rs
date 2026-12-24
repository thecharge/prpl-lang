//! Static type, unit, shape, taint, compliance, memory-boundary, and level checker
//! for PRPL (`S-LVL-1..4`, `S-TYP-1..35`, `S-CHK-1..8`, `S-CMP-1..6`, `S-SEC-1..5`,
//! `S-SET-1..8`, `S-MEM-14..23`, `S-EXE-3`).

mod call_result;
mod checker;
#[cfg(test)]
mod checker_tests;
pub mod cluster;
pub mod compliance;
mod expr_check;
pub mod levels;
pub mod lint;
pub mod memory;
pub mod soundness;
mod stmt_check;
pub mod test_tiers;
mod text_refinement;
pub mod units;

pub use cluster::{
    ClusterConfig, ClusterMemory, ClusterOtel, ClusterScheduler, StageConfig, parse_budget_bytes,
    parse_cluster_toml, validate_cluster_config,
};
pub use compliance::{
    AstMetadata, EscapeHatchRecord, FnMetadata, ast_metadata_to_json, callee_dotted_name,
    check_compliance_and_security, check_compliance_and_security_at_level,
    check_compliance_with_policy, summarize_metrics,
};
pub use levels::check_level_gates;
pub use memory::{MemoryCheckResult, WaitKind, check_memory_boundaries};
pub use soundness::{
    CanonicalRecordLayout, OverloadCandidate, OverloadSpecificity, SoundTy, check_soundness_passes,
    compute_record_layouts, describe_sound_ty, detect_recursive_types, field_receiver_type,
    generic_instantiation_error, is_type_compatible, resolve_overload,
};
pub use units::{ArrayShape, ShapeDim, UnitDim};

use checker::Checker;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::Program;
use std::collections::BTreeMap;

/// Static type representation inferred by `prpl-check`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Ty {
    /// 64-bit signed integer (`int`).
    Int,
    /// 64-bit IEEE 754 float (`float`).
    Float,
    /// Exact base-10 decimal (`decimal`).
    Decimal,
    /// UTF-8 string (`text`).
    Text,
    /// Boolean (`bool`).
    Bool,
    /// Unit/empty type (`void`).
    Void,
    /// Opaque external data (`read(...)`) that MUST pass through `as T`.
    Data,
    /// Named record type.
    Record(String),
    /// Homogeneous list `T[]`.
    List(Box<Ty>),
    /// Fallible result `T or ValidationError`.
    Result(Box<Ty>),
    /// Error placeholder preventing cascading diagnostics.
    Unknown,
}

/// Checked field metadata for a record type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldInfo {
    /// Scalar shape for a runtime record guard, when supported.
    pub guard_scalar: Option<prpl_syntax::ast::GuardScalar>,
    /// Whether a record may omit this field.
    pub optional: bool,
    /// Field name.
    pub name: String,
    /// Resolved field type.
    pub ty: Ty,
    /// Optional numeric or text length lower bound.
    pub min_bound: Option<i64>,
    /// Optional numeric or text length upper bound.
    pub max_bound: Option<i64>,
    /// Optional default string literal.
    pub default_text: Option<String>,
    /// Optional default integer literal.
    pub default_int: Option<i64>,
    /// Optional boolean literal, including an explicit false.
    pub default_bool: Option<bool>,
    /// IEEE bits preserve signed zero and allow exact schema comparisons.
    pub default_float_bits: Option<u64>,
}

impl FieldInfo {
    /// Whether a missing field can be filled from a scalar literal.
    #[must_use]
    pub const fn has_default(&self) -> bool {
        self.default_int.is_some()
            || self.default_text.is_some()
            || self.default_bool.is_some()
            || self.default_float_bits.is_some()
    }
}

/// Checked record schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSchema {
    /// Type name.
    pub name: String,
    /// Fields in canonical order.
    pub fields: Vec<FieldInfo>,
}

/// Checked function signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnSig {
    /// Parameter types.
    pub params: Vec<Ty>,
    /// Return type.
    pub ret: Ty,
}

/// Complete result of checking a PRPL program.
#[derive(Debug, Clone, Default)]
pub struct CheckResult {
    /// Resolved record schemas keyed by type name.
    pub records: BTreeMap<String, RecordSchema>,
    /// Resolved function signatures keyed by function name.
    pub functions: BTreeMap<String, FnSig>,
    /// Static diagnostics emitted before any code runs.
    pub diags: Vec<Diagnostic>,
}

/// Statically check a parsed PRPL `Program`.
pub fn check_program(program: &Program, file: &str) -> CheckResult {
    check_linked_program(program, prpl_syntax::origins::Sources::single(file))
}

fn check_resolved(program: &Program, sources: prpl_syntax::origins::Sources<'_>) -> CheckResult {
    let mut checker = Checker::new(sources.entry);
    checker.sources = sources;
    checker.collect_decls(program);
    checker.check_items(program);
    checker.result
}

/// Compatibility entry point for callers that previously selected the extra checks.
pub fn check_program_with_soundness(program: &Program, file: &str) -> CheckResult {
    check_program(program, file)
}

/// Preserve the original source for each declaration across both checking passes.
pub fn check_linked_program(
    program: &Program,
    sources: prpl_syntax::origins::Sources<'_>,
) -> CheckResult {
    let resolved = soundness::words::resolve(program, sources.entry);
    let mut result = check_resolved(&resolved, sources);
    merge_diagnostics(
        &mut result.diags,
        soundness::check_resolved(&resolved, sources),
    );
    merge_diagnostics(
        &mut result.diags,
        lint::check_markers_and_lint(&resolved, sources.entry),
    );
    result
}

fn merge_diagnostics(diags: &mut Vec<Diagnostic>, mut extra: Vec<Diagnostic>) {
    let mut primary = BTreeMap::<&Diagnostic, usize>::new();
    for diag in diags.iter() {
        *primary.entry(diag).or_default() += 1;
    }
    extra.retain(|diag| match primary.get_mut(diag) {
        Some(count) if *count > 0 => {
            *count -= 1;
            false
        }
        _ => true,
    });
    diags.extend(extra);
}

fn missing_record_field(
    file: &str,
    line: usize,
    record: &str,
    field: &str,
    span: Option<prpl_diag::Span>,
) -> Diagnostic {
    prpl_diag::checking::unknown_field(file, line, record, field).with_span(span)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_syntax::parse;

    #[test]
    fn shared_return_mismatch_is_reported_once_and_recovers() {
        let bad = "fn pick(): int { return `text` }\n";
        let check = |source: &str| {
            let parsed = parse(source, "return.prpl");
            assert!(parsed.diags.is_empty());
            check_program_with_soundness(&parsed.program, "return.prpl").diags
        };
        let diags = check(bad);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "E005");
        assert_eq!(
            diags[0].why,
            "The returned value does not match the function return type."
        );
        assert!(check(&bad.replace("`text`", "7")).is_empty());
    }

    #[test]
    fn repeated_diagnostics_consume_only_matching_occurrences() {
        let a = prpl_diag::expressions::filter_type("probe", 1);
        let b = prpl_diag::expressions::filter_type("probe", 2);
        let mut primary = vec![a.clone(), a.clone()];
        merge_diagnostics(
            &mut primary,
            vec![a.clone(), b.clone(), a.clone(), a.clone()],
        );
        assert_eq!(primary, [a.clone(), a.clone(), b, a]);
    }

    #[test]
    fn checks_01_adults_cleanly() {
        let src = include_str!("../../../tests/language/examples/01_adults.prpl");
        let parsed = parse(src, "01_adults.prpl");
        assert!(parsed.diags.is_empty());
        let checked = check_program(&parsed.program, "01_adults.prpl");
        assert!(checked.diags.is_empty(), "diags: {:?}", checked.diags);
        assert!(checked.records.contains_key("Person"));
    }

    #[test]
    fn catches_e003_e009_e010_and_provides_fix_patch() {
        let src = "let x = 1\nx += 1\nlet a = 1 / 2\nlet b = 1 + 2.0\n";
        let parsed = parse(src, "bad.prpl");
        let checked = check_program(&parsed.program, "bad.prpl");
        let codes: Vec<&str> = checked.diags.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"E003"));
        assert!(codes.contains(&"E009"));
        assert!(codes.contains(&"E010"));
        let e003 = checked
            .diags
            .iter()
            .find(|d| d.code == "E003")
            .expect("E003");
        assert_eq!(e003.patch.len(), 1);
    }
}
