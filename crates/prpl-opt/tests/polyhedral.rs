//! Prove which loop nests the optimizer actually changes, without running giant loops.

use prpl_opt::optimize_polyhedral_fn;
use prpl_pir::PirStmt;

fn check_nest(bound: i64, assignment: &str, expected: &[&str]) {
    let source = format!(
        "@allow_mutation(`accumulate`)\nfn f(): int {{
let mut c = [0,0,0,0]
for i in 0..2 {{
for j in 0..2 {{
for k in 0..{bound} {{
{assignment}
}}
}}
}}
return c[0]
}}"
    );
    let parsed = prpl_syntax::parse(&source, "cells.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "cells.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let mut module = prpl_pir::lower_program(&parsed.program, &checked);
    let function = &mut module.functions[0];
    let report = optimize_polyhedral_fn(function);
    assert_eq!(
        report.nests_tiled,
        usize::from(expected.len() == 6),
        "{assignment}"
    );
    let mut names = Vec::new();
    let mut body = &function.body;
    while let Some(PirStmt::ForRange {
        var, body: nested, ..
    }) = body
        .iter()
        .find(|stmt| matches!(stmt, PirStmt::ForRange { .. }))
    {
        names.push(var.as_str());
        body = nested;
    }
    assert_eq!(names, expected, "{assignment}");
}

const ORIGINAL: &[&str] = &["i", "j", "k"];
const TILED: &[&str] = &["__poly_ii_i", "__poly_kk_k", "__poly_jj_j", "i", "k", "j"];

#[test]
fn overlapping_cells_and_dependent_reads_preserve_source_order() {
    for assignment in [
        "c[j * 2 + j] += k",
        "c[i * 1 + j] += k",
        "c[i * 2 + i] += k",
        "c[i * 2 + j] += c[k]",
        "c[i * 2 + j] += 1 + c[k]",
        "c[i * 2 + j] = c[i * 2 + k] + 1",
    ] {
        check_nest(2, assignment, ORIGINAL);
    }
    check_nest(2, "c[i * 2 + j] += k * 2 + 1", TILED);
}

#[test]
fn last_safe_tile_boundary_and_overflow_are_distinct() {
    let assignment = "c[i * 2 + j] += 1";
    check_nest(i64::MAX - 31, assignment, ORIGINAL);
    check_nest(i64::MAX - 32, assignment, TILED);
}
