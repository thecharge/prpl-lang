#![forbid(unsafe_code)]
//! Focused mutation-killing tests covering memory boundaries, compliance metrics,
//! soundness indexing and operands, and core statement checking.

use prpl_check::{
    check_compliance_and_security_at_level, check_memory_boundaries, check_program,
    check_soundness_passes, parse_cluster_toml,
};
use prpl_pkg::ComplianceConfig;
use prpl_syntax::parse;
use std::collections::BTreeMap;

fn zero_storage_cluster() -> prpl_check::ClusterConfig {
    parse_cluster_toml(
        "[memory]\nbackend = \"tree\"\nspill = \"none\"\nbudget = \"64MB\"\n",
        "cluster.toml",
    )
    .expect("valid zero-storage cluster config")
}

fn memory_codes(src: &str) -> Vec<(String, String)> {
    let parsed = parse(src, "mem.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    check_memory_boundaries(
        &parsed.program,
        &zero_storage_cluster(),
        &BTreeMap::new(),
        "mem.prpl",
    )
    .diags
    .into_iter()
    .map(|d| (d.code, d.message))
    .collect()
}

fn level3_codes(src: &str) -> Vec<String> {
    let parsed = parse(src, "cmp.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let (_, diags) = check_compliance_and_security_at_level(
        &parsed.program,
        &ComplianceConfig::default(),
        3,
        "cmp.prpl",
    );
    diags.into_iter().map(|d| d.code).collect()
}

fn soundness_codes(src: &str) -> Vec<String> {
    let parsed = parse(src, "snd.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    check_soundness_passes(&parsed.program, "snd.prpl")
        .into_iter()
        .map(|d| d.code)
        .collect()
}

fn core_codes(src: &str) -> Vec<String> {
    let parsed = parse(src, "core.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    check_program(&parsed.program, "core.prpl")
        .diags
        .into_iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn memory_scalar_loop_assignment_and_limited_cap_loop_are_clean() {
    let scalar_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_memory_scalar_loop_assignment_and_limited_cap_lo.prpl"
    ));
    assert!(memory_codes(scalar_src).is_empty());

    let limited_cap = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_memory_scalar_loop_assignment_and_limited_cap_lo_2.prpl"
    ));
    assert!(memory_codes(limited_cap).is_empty());
}

#[test]
fn memory_unbounded_loops_distinguish_clean_from_heap_allocations() {
    let clean_loops = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_memory_unbounded_loops_distinguish_clean_from_he.prpl"
    ));
    assert!(memory_codes(clean_loops).is_empty());

    let list_loop = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_memory_unbounded_loops_distinguish_clean_from_he_2.prpl"
    ));
    let list_diags = memory_codes(list_loop);
    assert_eq!(list_diags.len(), 1);
    assert_eq!(list_diags[0].0, "E046");
    assert!(list_diags[0].1.contains("unbounded loop"));

    let nested_record = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_memory_unbounded_loops_distinguish_clean_from_he_3.prpl"
    ));
    let nested_diags = memory_codes(nested_record);
    assert_eq!(nested_diags.len(), 1);
    assert_eq!(nested_diags[0].0, "E046");
    assert!(nested_diags[0].1.contains("unbounded loop"));

    let yield_loop = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_alloc_nested.prpl"
    ));
    let yield_diags = memory_codes(yield_loop);
    assert_eq!(yield_diags.len(), 1);
    assert_eq!(yield_diags[0].0, "E046");
    assert!(yield_diags[0].1.contains("unbounded loop"));
}

#[test]
fn compliance_level3_allows_managed_state_lets_and_flags_plain_mutations() {
    let managed_top = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_compliance_level3_allows_managed_state_lets_and_.prpl"
    ));
    assert!(level3_codes(managed_top).is_empty());

    let plain_top = "let mut count: int = 1\n";
    assert_eq!(level3_codes(plain_top), vec!["E018"]);

    let managed_fn = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_compliance_level3_allows_managed_state_lets_and__2.prpl"
    ));
    assert!(level3_codes(managed_fn).is_empty());

    let mut_let_fn = r"fn local_mut() {
    let mut n: int = 1
}
";
    assert_eq!(level3_codes(mut_let_fn), vec!["E018"]);

    let assign_fn = r"fn reassign(x: int) {
    x = 2
}
";
    assert_eq!(level3_codes(assign_fn), vec!["E018"]);
}

#[test]
fn soundness_indexed_reads_and_writes_on_optional_and_null_bases() {
    // Reading from Optional(Record) yields Optional(field_ty), rejecting incompatible target.
    let opt_read_bad = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_soundness_indexed_reads_and_writes_on_optional_a.prpl"
    ));
    assert_eq!(soundness_codes(opt_read_bad), vec!["E005"]);

    // Writing to Optional(Record) only flags invalid assignment target (no extra field E005).
    let opt_write = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_f.prpl"
    ));
    assert_eq!(soundness_codes(opt_write), vec!["E005"]);

    // Reading from Null returns Null (rejects int) AND checks key expression (catches E009).
    let null_read_type = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_f_2.prpl"
    ));
    assert_eq!(soundness_codes(null_read_type), vec!["E005"]);

    let null_read_key_err = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_f_3.prpl"
    ));
    assert_eq!(soundness_codes(null_read_key_err), vec!["E009"]);

    // Writing to Null only flags invalid assignment target (no extra Null vs int E005).
    let null_write = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_f_4.prpl"
    ));
    assert_eq!(soundness_codes(null_write), vec!["E005"]);
}

#[test]
fn soundness_orderable_checks_left_right_disjoint_union_and_return_suppression() {
    // Left unorderable, right orderable union overlapping bool (disjoint == false).
    let left_unorderable = r"fn f(u: int | bool): bool {
    return true < u
}
";
    assert_eq!(soundness_codes(left_unorderable), vec!["E005"]);

    // Left orderable union overlapping bool, right unorderable (disjoint == false).
    let right_unorderable = r"fn f(u: int | bool): bool {
    return u < true
}
";
    assert_eq!(soundness_codes(right_unorderable), vec!["E005"]);

    // Both orderable, but disjoint (int < text).
    let both_orderable_disjoint = r"fn f(): bool {
    return 1 < `a`
}
";
    assert_eq!(soundness_codes(both_orderable_disjoint), vec!["E005"]);

    // Union with NO orderable members (bool | null).
    let unorderable_union = r"fn f(a: bool | null, b: bool | null): bool {
    return a < b
}
";
    assert_eq!(soundness_codes(unorderable_union), vec!["E005"]);

    // Invalid ordering returns Unknown so returning it from `: int` produces ONLY 1 E005.
    let suppress_cascade = r"fn f(): int {
    return true < false
}
";
    assert_eq!(soundness_codes(suppress_cascade), vec!["E005"]);
}

#[test]
fn core_and_soundness_check_exported_statements_assignments_and_while_conditions() {
    // Exported top-level statements are checked by both core checker and soundness pass.
    let export_div = "export let ratio = 1 / 2\n";
    assert_eq!(core_codes(export_div), vec!["E009"]);
    assert_eq!(soundness_codes(export_div), vec!["E009"]);

    // Core checker detects assignment type mismatch directly.
    let assign_bad = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_core_and_soundness_check_exported_statements_ass.prpl"
    ));
    assert_eq!(core_codes(assign_bad), vec!["E005"]);

    let assign_ok = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_core_and_soundness_check_exported_statements_ass_2.prpl"
    ));
    assert!(core_codes(assign_ok).is_empty());

    // While loop condition: bool passes, non-bool fails.
    let while_ok = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_core_and_soundness_check_exported_statements_ass_3.prpl"
    ));
    assert!(core_codes(while_ok).is_empty());

    let while_bad = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/mutation_kill_suite_core_and_soundness_check_exported_statements_ass_4.prpl"
    ));
    assert_eq!(core_codes(while_bad), vec!["E005"]);
}
