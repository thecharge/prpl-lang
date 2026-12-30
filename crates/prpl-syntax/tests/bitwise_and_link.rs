#![forbid(unsafe_code)]
//! Targeted tests for `bitwise.rs`, `link.rs`, and `parser_expr.rs` integer literal parsing.

use prpl_syntax::ast::{Expr, Item, Pattern, Stmt, UnaryOp};
use prpl_syntax::bitwise::{IntFormat, Width};
use prpl_syntax::link::{AliasMap, ModuleSymbols, Rewriter, scope_file_locals};
use prpl_syntax::parse;

fn fmt(width: Width, signed: bool) -> IntFormat {
    IntFormat { width, signed }
}

#[test]
fn wide_literal_extracts_positive_and_negated_wide_ints_only() {
    let pos = Expr::WideInt {
        limbs: [1, 2, 0, 0, 0, 0, 0, 0],
        unit: None,
        line: 7,
    };
    assert_eq!(
        IntFormat::wide_literal(&pos),
        Some(([1, 2, 0, 0, 0, 0, 0, 0], false, 7))
    );

    let with_unit = Expr::WideInt {
        limbs: [1, 0, 0, 0, 0, 0, 0, 0],
        unit: Some("px".to_owned()),
        line: 8,
    };
    assert_eq!(IntFormat::wide_literal(&with_unit), None);

    let neg = Expr::Unary {
        op: UnaryOp::Neg,
        expr: Box::new(pos.clone()),
        line: 9,
    };
    assert_eq!(
        IntFormat::wide_literal(&neg),
        Some(([1, 2, 0, 0, 0, 0, 0, 0], true, 9))
    );

    let neg_non_wide = Expr::Unary {
        op: UnaryOp::Neg,
        expr: Box::new(Expr::Int {
            value: 5,
            unsigned_pattern: false,
            unit: None,
            line: 10,
        }),
        line: 10,
    };
    assert_eq!(IntFormat::wide_literal(&neg_non_wide), None);
}

#[test]
fn fits_wide_checks_exact_boundaries_for_signed_and_unsigned_widths() {
    let i8_f = fmt(Width::Byte, true);
    let u8_f = fmt(Width::Byte, false);
    let i128_f = fmt(Width::Quad, true);
    let u128_f = fmt(Width::Quad, false);
    let i256_f = fmt(Width::Oct, true);
    let i512_f = fmt(Width::Hex, true);
    let u512_f = fmt(Width::Hex, false);

    let cases: &[(IntFormat, [u64; 8], bool, bool)] = &[
        (u8_f, [0; 8], false, true),
        (u8_f, [0; 8], true, true),
        (i8_f, [0; 8], true, true),
        (u8_f, [1, 0, 0, 0, 0, 0, 0, 0], true, false),
        (u512_f, [1, 0, 0, 0, 0, 0, 0, 0], true, false),
        (i8_f, [127, 0, 0, 0, 0, 0, 0, 0], false, true),
        (i8_f, [128, 0, 0, 0, 0, 0, 0, 0], false, false),
        (i8_f, [128, 0, 0, 0, 0, 0, 0, 0], true, true),
        (i8_f, [129, 0, 0, 0, 0, 0, 0, 0], true, false),
        (u8_f, [255, 0, 0, 0, 0, 0, 0, 0], false, true),
        (u8_f, [256, 0, 0, 0, 0, 0, 0, 0], false, false),
        (
            i128_f,
            [u64::MAX, (1u64 << 63) - 1, 0, 0, 0, 0, 0, 0],
            false,
            true,
        ),
        (i128_f, [0, 1u64 << 63, 0, 0, 0, 0, 0, 0], false, false),
        (i128_f, [0, 1u64 << 63, 0, 0, 0, 0, 0, 0], true, true),
        (i128_f, [1, 1u64 << 63, 0, 0, 0, 0, 0, 0], true, false),
        (i128_f, [0, 1u64 << 63, 1, 0, 0, 0, 0, 0], true, false),
        (i128_f, [0, 1u64 << 63, 0, 1, 0, 0, 0, 0], true, false),
        (i128_f, [0, 0, 1, 0, 0, 0, 0, 0], false, false),
        (i128_f, [0, 0, 0, 1, 0, 0, 0, 0], false, false),
        (u128_f, [u64::MAX, u64::MAX, 0, 0, 0, 0, 0, 0], false, true),
        (u128_f, [0, 0, 1, 0, 0, 0, 0, 0], false, false),
        (i256_f, [0, 0, 0, 1u64 << 63, 0, 0, 0, 0], true, true),
        (i256_f, [0, 1, 0, 1u64 << 63, 0, 0, 0, 0], true, false),
        (i256_f, [1, 0, 0, 1u64 << 63, 0, 0, 0, 0], true, false),
        (i256_f, [0, 0, 0, 1u64 << 63, 0, 1, 0, 0], true, false),
        (u512_f, [u64::MAX; 8], false, true),
        (i512_f, [0, 0, 0, 0, 0, 0, 0, 1u64 << 63], true, true),
        (i512_f, [0, 0, 0, 0, 0, 0, 0, 1u64 << 63], false, false),
        (
            i512_f,
            [
                u64::MAX,
                u64::MAX,
                u64::MAX,
                u64::MAX,
                u64::MAX,
                u64::MAX,
                u64::MAX,
                (1u64 << 63) - 1,
            ],
            false,
            true,
        ),
    ];
    for &(format, limbs, negative, want) in cases {
        assert_eq!(format.fits_wide(limbs, negative), want);
    }
}

#[test]
fn scope_file_locals_hashes_distinct_labels_and_skips_wildcards_and_duplicates() {
    let src =
        "let _ = 0\nlet dup = 1\nlet dup = 2\nlet priv_x = 10\nfn f(): int { return priv_x }\n";
    let mut a = parse(src, "ab.prpl").program;
    let mut b = parse(src, "ba.prpl").program;
    scope_file_locals("ab.prpl", &mut a.items);
    scope_file_locals("ba.prpl", &mut b.items);

    let let_names = |items: &[Item]| -> Vec<String> {
        items
            .iter()
            .filter_map(|it| match it {
                Item::Stmt(Stmt::Let {
                    pat: Pattern::Ident(n),
                    ..
                }) => Some(n.clone()),
                _ => None,
            })
            .collect()
    };
    let names_a = let_names(&a.items);
    let names_b = let_names(&b.items);
    assert_eq!(names_a[0], "_");
    assert_eq!(names_a[1], "dup");
    assert_eq!(names_a[2], "dup");
    assert!(names_a[3].starts_with("__prpl_f"));
    assert!(names_a[3].ends_with("__priv_x"));
    // "ab.prpl" and "ba.prpl" have identical XOR of bytes; FNV multiply must distinguish them.
    assert_ne!(names_a[3], names_b[3]);
}

fn rewrite_item_names(prefix: &str, src: &str, decls_src: &str) -> Vec<String> {
    let decls = parse(decls_src, "d.prpl").program;
    let mut prog = parse(src, "m.prpl").program;
    let local = ModuleSymbols::collect(prefix.to_owned(), &decls.items);
    let imports = AliasMap::new();
    let rw = Rewriter::new(&local, &imports);
    for item in &mut prog.items {
        rw.item(item);
    }
    prog.items
        .into_iter()
        .filter_map(|it| match it {
            Item::Stmt(Stmt::Let {
                pat: Pattern::Ident(n),
                ..
            }) => Some(n),
            Item::FnDecl(fd) => Some(fd.name),
            _ => None,
        })
        .collect()
}

#[test]
fn rewriter_qualifies_only_listed_globals_and_functions_when_prefix_present() {
    let decls = "let renamed = 2\nfn f_ren(): int { return 2 }\n";
    let src = "let kept = 1\nlet renamed = 2\nfn f_kept(): int { return 1 }\nfn f_ren(): int { return 2 }\n";

    assert_eq!(
        rewrite_item_names("mod__", src, decls),
        vec!["kept", "mod__renamed", "f_kept", "mod__f_ren"]
    );
    assert_eq!(
        rewrite_item_names("", src, decls),
        vec!["kept", "renamed", "f_kept", "f_ren"]
    );
}

#[test]
fn parse_int_literals_distinguish_zero_unsigned_pattern_wide_and_overflow() {
    let parsed = parse(
        "let z = 0\nlet hi = 0x8000_0000_0000_0000\nlet w = 0x1_0000_0000_0000_0000\n",
        "ints.prpl",
    );
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    assert!(matches!(
        &parsed.program.items[0],
        Item::Stmt(Stmt::Let {
            value: Expr::Int {
                value: 0,
                unsigned_pattern: false,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        &parsed.program.items[1],
        Item::Stmt(Stmt::Let {
            value: Expr::Int {
                value: i64::MIN,
                unsigned_pattern: true,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        &parsed.program.items[2],
        Item::Stmt(Stmt::Let {
            value: Expr::WideInt {
                limbs: [0, 1, 0, 0, 0, 0, 0, 0],
                ..
            },
            ..
        })
    ));

    let too_wide = format!("let ovf = 0x1{}\n", "0".repeat(128));
    let ovf_parsed = parse(&too_wide, "ovf.prpl");
    assert!(!ovf_parsed.diags.is_empty());
}
