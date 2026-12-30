#![forbid(unsafe_code)]
//! Targeted tests for wide integer literal and magnitude lowering in `prpl-pir`.

use prpl_check::check_program;
use prpl_pir::{PirExpr, PirStmt, PirWord, lower_program};
use prpl_syntax::ast::UnaryOp;
use prpl_syntax::bitwise::{IntFormat, Width};
use prpl_syntax::parse;

#[test]
fn unary_wide_int_distinguishes_negation_from_complement() {
    let src = "let neg = -0x1_0000_0000_0000_0000\nlet comp = ~0x1_0000_0000_0000_0000\n";
    let parsed = parse(src, "wide_unary.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "wide_unary.prpl");
    let pir = lower_program(&parsed.program, &checked);

    assert!(matches!(
        &pir.main_stmts[0],
        PirStmt::Let {
            value: PirExpr::Word {
                format: IntFormat {
                    width: Width::Hex,
                    signed: true,
                },
                operation: PirWord::Wide([0, 1, 0, 0, 0, 0, 0, 0], true),
                ..
            },
            ..
        }
    ));
    assert!(matches!(
        &pir.main_stmts[1],
        PirStmt::Let {
            value: PirExpr::Unary {
                op: UnaryOp::Complement,
                ..
            },
            ..
        }
    ));
}

#[test]
fn cast_and_let_bindings_preserve_wide_literals_and_u64_magnitudes() {
    let src = "\
let cast_wide = 0x1_0000_0000_0000_0000 as i128
let cast_mag = 0x8000_0000_0000_0000 as u64
let bind_wide: i128 = 0x1_0000_0000_0000_0000
let bind_mag: u64 = 0x8000_0000_0000_0000
";
    let parsed = parse(src, "wide_cast.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "wide_cast.prpl");
    let pir = lower_program(&parsed.program, &checked);

    assert!(matches!(
        &pir.main_stmts[0],
        PirStmt::Let {
            value: PirExpr::As { expr, .. },
            ..
        } if matches!(
            expr.as_ref(),
            PirExpr::Word {
                format: IntFormat {
                    width: Width::Quad,
                    signed: true,
                },
                operation: PirWord::Wide([0, 1, 0, 0, 0, 0, 0, 0], false),
                ..
            }
        )
    ));
    assert!(matches!(
        &pir.main_stmts[1],
        PirStmt::Let {
            value: PirExpr::As { expr, .. },
            ..
        } if matches!(
            expr.as_ref(),
            PirExpr::Word {
                format: IntFormat {
                    width: Width::Double,
                    signed: false,
                },
                operation: PirWord::Magnitude(0x8000_0000_0000_0000),
                ..
            }
        )
    ));
    assert!(matches!(
        &pir.main_stmts[2],
        PirStmt::Let {
            value: PirExpr::Word {
                format: IntFormat {
                    width: Width::Quad,
                    signed: true,
                },
                operation: PirWord::Wide([0, 1, 0, 0, 0, 0, 0, 0], false),
                ..
            },
            ..
        }
    ));
    assert!(matches!(
        &pir.main_stmts[3],
        PirStmt::Let {
            value: PirExpr::Word {
                format: IntFormat {
                    width: Width::Double,
                    signed: false,
                },
                operation: PirWord::Magnitude(0x8000_0000_0000_0000),
                ..
            },
            ..
        }
    ));
}
