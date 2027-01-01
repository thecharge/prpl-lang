//! Mutation-killing tests for `wide_int` and `soundness` (`indexed`, `stmt`, `graph`, `operands`).

use prpl_check::check_program;
use prpl_syntax::parse;

const WIDE_VALID_SRC: &str =
    include_str!("../../../assets/prpl/mut_group_b/check/wide_int_valid.prpl");
const WIDE_ERR_SRC: &str =
    include_str!("../../../assets/prpl/mut_group_b/check/wide_int_errors.prpl");
const SOUNDNESS_SRC: &str =
    include_str!("../../../assets/prpl/mut_group_b/check/soundness_cases.prpl");

#[test]
fn wide_int_inferred_from_param_as_and_fn_call_passes() {
    let parsed = parse(WIDE_VALID_SRC, "wide_int_valid.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let res = check_program(&parsed.program, "wide_int_valid.prpl");
    let wide_diags: Vec<_> = res
        .diags
        .iter()
        .filter(|d| d.code == prpl_diag::code::E001)
        .collect();
    assert!(
        wide_diags.is_empty(),
        "expected no wide_int E001 diagnostics for inferred i128 wide literals, got: {wide_diags:?}"
    );
}

#[test]
fn wide_int_scope_shadowing_pop_and_child_expressions_fail() {
    let parsed = parse(WIDE_ERR_SRC, "wide_int_errors.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let res = check_program(&parsed.program, "wide_int_errors.prpl");
    let lines: Vec<usize> = res.diags.iter().map(|d| d.line).collect();

    // Line 5: shadowed i64 in inner block (kills `.rev()` and block `scopes.push`).
    assert!(
        lines.contains(&5),
        "expected wide_int diag at line 5: {:?}",
        res.diags
    );
    // Line 17: outer i64 after inner i128 block pops (kills block `scopes.pop`).
    assert!(
        lines.contains(&17),
        "expected wide_int diag at line 17: {:?}",
        res.diags
    );
    // Line 28: top_x i64 after fn_scope_a(top_x: i128) pops (kills fn `scopes.pop`).
    assert!(
        lines.contains(&28),
        "expected wide_int diag at line 28: {:?}",
        res.diags
    );
    // Lines 32, 33, 34: untyped wide literals in `is`, `or`, and call callee (kills L237, L266, L344).
    for expected_line in [32usize, 33, 34] {
        assert!(
            res.diags.iter().any(|d| d.line == expected_line
                && (d.message.contains("integer literal")
                    || d.message.contains("overflow")
                    || d.message.contains("64-bit"))),
            "expected wide_int overflow diag at line {expected_line}: {:?}",
            res.diags
        );
    }
}

#[test]
fn soundness_indexed_stmt_graph_and_operands_mutations() {
    let parsed = parse(SOUNDNESS_SRC, "soundness_cases.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let res = check_program(&parsed.program, "soundness_cases.prpl");

    // Line 5: fill(4, v) with bounded var keeps element bounds (kills indexed L13, L33).
    assert!(
        res.diags.iter().any(|d| d.line == 5),
        "expected diag at line 5 (fill non-literal): {:?}",
        res.diags
    );
    // Line 11: record with bounded var keeps field bounds (kills indexed L51).
    assert!(
        res.diags.iter().any(|d| d.line == 11),
        "expected diag at line 11 (record non-literal): {:?}",
        res.diags
    );
    // Line 16: bounded list [5, 999] rejects second element (kills indexed L237 `.all` -> `.any`).
    assert!(
        res.diags.iter().any(|d| d.line == 16),
        "expected diag at line 16 (bounded list): {:?}",
        res.diags
    );
    // Line 21: optional record index yields Optional(int), incompatible with int (kills L425, L426).
    assert!(
        res.diags.iter().any(|d| d.line == 21),
        "expected diag at line 21 (optional record index): {:?}",
        res.diags
    );
    // Line 23: null record index yields Null, incompatible with int (kills L433, L435).
    assert!(
        res.diags.iter().any(|d| d.line == 23),
        "expected diag at line 23 (null record index): {:?}",
        res.diags
    );
    // Line 29: bare `return` in bool function (kills stmt L456, L457).
    assert!(
        res.diags.iter().any(|d| d.line == 29),
        "expected diag at line 29 (bare return in bool fn): {:?}",
        res.diags
    );
    // Line 33: graph.new(1) wrong argument count (kills graph L55).
    assert!(
        res.diags.iter().any(|d| d.line == 33),
        "expected diag at line 33 (graph.new arity): {:?}",
        res.diags
    );
    // Line 38: `true < false` unorderable comparison (kills operands L55).
    assert!(
        res.diags.iter().any(|d| d.line == 38),
        "expected diag at line 38 (unorderable comparison): {:?}",
        res.diags
    );
    // Line 45: `other.finish` does not match check param `w` (kills text_refinement L224).
    assert!(
        !res.diags
            .iter()
            .any(|d| d.line == 45 && d.message.contains("must not match other")),
        "unexpected text_refinement diag at line 45: {:?}",
        res.diags
    );
}
