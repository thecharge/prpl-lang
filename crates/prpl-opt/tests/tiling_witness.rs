//! Check which loop nests can safely use tiling.
use prpl_opt::optimize_polyhedral_fn;

fn tiles(assignment: &str, rows: &str) -> usize {
    let program = format!(
        "@allow_mutation(`row updates`)\nfn f(): int {{\nlet mut c = [0,0,0,0]\nlet a = [0,1,2,3]\nlet __poly_offset = 1\nfor i in 0..{rows} {{\nfor j in 0..2 {{\nfor k in 0..2 {{\n{assignment}\n}}\n}}\n}}\nreturn c[0]\n}}"
    );
    let text = if assignment.contains("__poly_index") {
        program.replace("for i ", "for __poly_index ")
    } else if assignment.contains("__poly_buf") {
        program
            .replace("mut c =", "mut __poly_buf =")
            .replace("return c", "return __poly_buf")
    } else {
        program
    };
    let parsed = prpl_syntax::parse(&text, "tile.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "tile.prpl");
    let mut lowered = prpl_pir::lower_program(&parsed.program, &checked);
    optimize_polyhedral_fn(&mut lowered.functions[0]).nests_tiled
}

#[test]
fn tile_names_are_reserved_in_every_position() {
    for statement in [
        "c[__poly_index * 2 + j] += k",
        "c[i * 2 + j] += __poly_offset",
        "__poly_buf[i * 2 + j] += k",
    ] {
        assert_eq!(tiles(statement, "2"), 0, "{statement}");
    }
    assert_eq!(tiles("c[i * 2 + j] += k", "2"), 1);
}
#[test]
fn overlap_and_other_update_operators_cannot_be_interchanged() {
    for statement in [
        "c[i+j] += k",
        "c[i * 2 + j] += abs(k)",
        "c[i * 2 + j] = a[i * 2 + j] + k",
        "c[i * 2 + j] -= c[i * 2 + j] + k",
    ] {
        assert_eq!(tiles(statement, "2"), 0, "{statement}");
    }
    assert_eq!(tiles("c[i * 2 + j] = c[i * 2 + j] + k", "2"), 1);
}
#[test]
fn reject_flat_size_overflow_before_tiling() {
    let statement = "c[i * 2 + j] += k";
    assert_eq!(tiles(statement, "4611686018427387904"), 0);
    assert_eq!(tiles(statement, "4611686018427387903"), 1);
}
