//! Regression tests for alpha.8.7 Task 8.3:
//! - Optional record field/index propagation (`r.x`, `r[`x`]`, `xs[0]`)
//! - Rejection of unknown scalar properties (`(1).foo`, `null.x`)
//! - Flow-fact expiration across mutations and calls
use prpl_check::check_program_with_soundness;
use prpl_syntax::parse;

fn errors(source: &str) -> Vec<prpl_diag::Diagnostic> {
    let output = parse(source, "alpha87.prpl");
    assert!(output.diags.is_empty(), "{:?}", output.diags);
    check_program_with_soundness(&output.program, "alpha87.prpl").diags
}

#[test]
fn optional_record_reads_fail_e005_locally_and_across_function_boundaries() {
    let prefix = "type R = { x: int }\nfn inc(v: int): int { return v + 1 }\n";
    for bad in [
        format!("{prefix}let r: R? = null\nlet n: int = r.x\nprint(n)"),
        format!("{prefix}let r: R? = null\nprint(inc(r.x))"),
        format!("{prefix}fn read(r: R?): int {{ return r.x }}"),
        format!("{prefix}fn read(r: R?): int {{ return r[`x`] }}"),
        format!("{prefix}type W = {{ v: int }}\nlet r: R? = null\nlet w: W = {{ v: r.x }}"),
        format!("{prefix}let r: R? = null\nlet n = r.x + 1"),
        "let n: int = null.x\nprint(n)".to_owned(),
        "let n = (1).foo\nprint(n)".to_owned(),
        "let xs: int[]? = null\nlet n: int = xs[0]\nprint(n)".to_owned(),
    ] {
        let diags = errors(&bad);
        assert!(
            diags.iter().any(|d| d.code == "E005"),
            "expected E005 for:\n{bad}\ngot: {diags:?}"
        );
    }
}

#[test]
fn optional_record_fallback_optional_target_and_narrowing_succeed() {
    let prefix = "type R = { x: int }\nfn inc(v: int): int { return v + 1 }\n";
    for good in [
        format!("{prefix}fn read(r: R?): int? {{ return r.x }}"),
        format!("{prefix}fn read(r: R?): int? {{ return r[`x`] }}"),
        format!("{prefix}fn read(r: R?): int {{ return r.x or 0 }}"),
        format!("{prefix}fn read(r: R?): int {{ return r[`x`] or 0 }}"),
        format!("{prefix}fn read(r: R?): int {{ if r != null {{ return inc(r.x) }}\n return 0 }}"),
        "let n = (-5).abs\nprint(n)".to_owned(),
        "let s = `abc`.len\nprint(s)".to_owned(),
    ] {
        let diags = errors(&good);
        assert!(
            diags.is_empty(),
            "expected 0 errors for:\n{good}\ngot: {diags:?}"
        );
    }
}

#[test]
fn flow_narrowing_expires_after_reassignment() {
    let bad = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/alpha87_soundness_flow_narrowing_expires_after_reassignment.prpl"
    ));
    let diags = errors(bad);
    assert!(
        diags.iter().any(|d| d.code == "E005"),
        "expected E005 after reassignment to null, got: {diags:?}"
    );
}

#[test]
fn task_7_1_and_10_1_while_bool_and_mutable_reassignment_rejected() {
    let bad_while = "for 123 { stop }\n";
    let diags_while = errors(bad_while);
    assert!(
        !diags_while.is_empty(),
        "expected error for non-bool `for 123`"
    );

    let bad_assign = "let mut x: int = 1\nx = `no`\n";
    let diags_assign = errors(bad_assign);
    assert!(
        !diags_assign.is_empty(),
        "expected error for `let mut x: int = 1; x = \"no\"`"
    );
}
