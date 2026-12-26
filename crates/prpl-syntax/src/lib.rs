//! PRPL frontend syntax crate: UTF-8 longest-match lexer, lossless `rowan` CST,
//! typed AST parser matching `prpl.gbnf`, and canonical formatter (`prpl fmt`).

pub mod aliases;
pub mod arena;
pub mod art;
pub mod ast;
pub mod bindings;
pub mod bitwise;
pub mod coverage;
pub mod cst;
pub mod dependencies;
pub mod fmt;
mod imports;
mod interp_fmt;
pub mod lexer;
pub mod link;
pub mod mapped;
mod operators;
pub mod origins;
pub mod parser;
mod parser_expr;
mod parser_keys;
mod parser_type;
pub mod primary;
pub mod range_guard;
mod record_composition;
pub mod record_contract;
pub mod record_ranges;
pub mod simd_lex;
pub mod token;
pub mod visitor;
pub mod word_or;

pub use ast::{Program, Stmt};
pub use cst::SyntaxNode;
pub use fmt::{format_source, format_source_checked, is_canonical};
pub use interp_fmt::interpolation_ranges;
pub use lexer::lex;
pub use parser::{ParseOutput, parse};
pub use token::{RESERVED_KEYWORDS, Span, SyntaxKind, Token};
pub use visitor::{AstVisitor, walk_block, walk_expr, walk_item, walk_program, walk_stmt};

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::path::Path;

    #[test]
    fn lexer_recognizes_all_27_reserved_keywords() {
        assert_eq!(RESERVED_KEYWORDS.len(), 27);
        for &kw in RESERVED_KEYWORDS {
            let (toks, diags) = lex(kw, "kw.prpl");
            assert!(diags.is_empty(), "unexpected diag for {kw}");
            assert!(toks[0].kind.is_keyword(), "{kw} must lex as keyword");
        }
    }

    #[test]
    fn lossless_cst_reconstructs_exact_source_bytes() {
        let src = "// header\nlet x = 42\nlet msg = `hi {x}`\n";
        let out = parse(src, "test.prpl");
        assert!(out.diags.is_empty(), "diags: {:?}", out.diags);
        assert_eq!(out.cst.text().to_string(), src);
    }

    #[test]
    fn parser_rejects_semicolons_and_chained_comparisons() {
        let semi = parse("let x = 1;\n", "semi.prpl");
        assert!(semi.diags.iter().any(|d| d.code == "E001"));

        let chain = parse("let ok = 1 < 2 < 3\n", "chain.prpl");
        assert!(chain.diags.iter().any(|d| d.code == "E001"));
    }

    #[test]
    fn parser_parses_all_language_examples_and_book_files() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/language");
        let mut checked = 0usize;
        for dir in ["examples", "book"] {
            let folder = fixtures.join(dir);
            for entry in std::fs::read_dir(&folder).expect("read fixture directory") {
                let path = entry.expect("dir entry").path();
                if path.extension().and_then(|s| s.to_str()) != Some("prpl") {
                    continue;
                }
                let src = std::fs::read_to_string(&path).expect("read prpl");
                let name = path.display().to_string();
                let out = parse(&src, &name);
                assert!(
                    out.diags.is_empty(),
                    "failed parsing {name}: {:?}",
                    out.diags
                );
                assert_eq!(out.cst.text().to_string(), src);
                checked += 1;
            }
        }
        assert!(
            checked >= 15,
            "expected at least 15 language fixtures, got {checked}"
        );
    }

    #[test]
    fn formatter_canonicalizes_loose_spacing_and_preserves_comments() {
        let messy = "// note\nlet   x=1+2\nif x>0{\nprint(`ok`)\n}\n";
        let formatted = format_source(messy);
        assert_eq!(
            formatted,
            "// note\nlet x = 1 + 2\nif x > 0 {\n    print(`ok`)\n}\n"
        );
        assert!(is_canonical(&formatted));
        assert!(!is_canonical(messy));
    }

    #[test]
    fn cst_kind_roundtrip_and_invalid_raw_fallback() {
        use rowan::Language as _;
        let raw = cst::PrplLanguage::kind_to_raw(SyntaxKind::KwFn);
        assert_eq!(cst::PrplLanguage::kind_from_raw(raw), SyntaxKind::KwFn);
        assert_eq!(
            cst::PrplLanguage::kind_from_raw(rowan::SyntaxKind(u16::MAX)),
            SyntaxKind::Error
        );
    }

    #[test]
    fn lexer_handles_numbers_strings_operators_and_errors() {
        let valid = "0xFF_01 0b1010_01 3.14e-2 19.99d 9.81<m/s^2> `a\\n{1 + 2}` `line1\nline2` += -= *= /= |> => && || == != <= >= .. ... ? @ & | ^ % ! /// doc\r\n// cmt\n";
        let (toks, diags) = lex(valid, "lex.prpl");
        assert!(diags.is_empty(), "diags: {diags:?}");
        assert!(toks.iter().any(|t| t.kind == SyntaxKind::DocComment));
        assert!(toks.iter().any(|t| t.kind == SyntaxKind::Comment));
        assert!(toks.iter().any(|t| t.kind == SyntaxKind::PipeGt));
        assert!(toks.iter().any(|t| t.kind == SyntaxKind::FatArrow));
        assert!(toks.iter().any(|t| t.kind == SyntaxKind::DotDotDot));
        assert!(toks.iter().any(|t| t.kind == SyntaxKind::IntLit));
        assert!(toks.iter().any(|t| t.kind == SyntaxKind::FloatLit));

        // Lexical error paths: unterminated single-line, EOF string, EOF triple string, unknown char.
        for bad in ["\"unterminated\n", "\"eof", "\"\"\"triple eof", "$"] {
            let (_, errs) = lex(bad, "bad.prpl");
            assert!(
                errs.iter().any(|d| d.code == "E001"),
                "expected E001 for {bad:?}"
            );
        }
    }

    #[test]
    fn formatter_handles_units_pipes_unary_minus_and_lex_errors() {
        let src = "let a = -1\nlet g: float<m/s^2> = 9.81<m/s^2>\nlet xs = [1, 2]\nlet m = {}\n\n\nlet y = xs\n|> len()\n@pure\nfn f(x: int): int {\n    return -x\n}\n";
        let formatted = format_source(src);
        assert!(formatted.contains("let a = -1"));
        assert!(formatted.contains("float<m/s^2>"));
        assert!(formatted.contains("9.81<m/s^2>"));
        assert!(formatted.contains("let m = {}"));
        assert!(formatted.contains("    |> len()"));
        assert!(formatted.contains("@pure\nfn f(x: int): int"));
        assert!(is_canonical(&formatted));

        // Lex errors return input unchanged.
        let broken = "let s = `unterminated\n";
        assert_eq!(format_source(broken), broken);
    }

    #[test]
    fn parser_handles_syntax_errors_and_all_level_constructs() {
        // Exercise syntax error recovery paths (including malformed enum and stray brace).
        for bad in [
            "let fn = 1\n",
            "let 123 = 1\n",
            "let x = 1 let y = 2\n",
            "fn f(x: int { return x }\n",
            "if true { print(1) } else 42\n",
            "for x in [1, 2] print(x)\n",
            "enum Bad { Rgb(r: int) }\n",
            "}\n",
        ] {
            let out = parse(bad, "err.prpl");
            assert!(
                !out.diags.is_empty(),
                "expected parse diagnostic for {bad:?}"
            );
        }

        // Exercise Level 2/3 grammar forms (enum, extern, prove, defer, yield, cap, closures, pipes, record/list, is, or).
        let rich = r"
use `std/math`
export type Alias = int | text
export enum Color {
    Red
    Rgb(int, int, int)
}
extern fn c_abs(x: int): int
prove `nonneg` {
    let x: int = any()
    assert(x * x >= 0)
}
fn demo(xs: int[]): int {
    defer print(`done`)
    let f = (a: int) => a + 1
    let mut sum = 0
    let [p, q] = [1, 2]
    let m = { k: p + q }
    let v = xs[0] or 0
    if v is int {
        sum += f(v)
    } else if v == 0 {
        skip
    } else {
        stop
    }
    for i in 0..3 cap 2 {
        yield i
    }
    for sum < 10 {
        sum += 1
    }
    for {
        stop
    }
    let piped = xs |> len()
    return sum + piped + m.k
}
";
        let out = parse(rich, "rich.prpl");
        assert!(out.diags.is_empty(), "diags: {:?}", out.diags);
        assert_eq!(out.cst.text().to_string(), rich);
    }

    #[test]
    fn token_predicates_cover_keywords_and_trivia() {
        assert!(!SyntaxKind::Ident.is_keyword());
        assert!(!SyntaxKind::IntLit.is_keyword());
        assert!(!SyntaxKind::Plus.is_keyword());
        assert!(!SyntaxKind::Eof.is_keyword());
        assert!(SyntaxKind::KwLet.is_keyword());
        assert!(SyntaxKind::KwYield.is_keyword());

        assert!(SyntaxKind::Whitespace.is_trivia());
        assert!(SyntaxKind::Comment.is_trivia());
        assert!(SyntaxKind::DocComment.is_trivia());
        assert!(!SyntaxKind::Newline.is_trivia());
        assert!(!SyntaxKind::Ident.is_trivia());
    }

    #[test]
    fn lexer_tracks_positions_utf8_escapes_and_all_operators() {
        let src = "a != b\n`x\\`y { {k: 1}.k }`\n`a\"\"b\nα`\n1e+3\n// c\n-= *= /= || ;\n";
        let (toks, diags) = lex(src, "ops.prpl");
        assert!(diags.is_empty(), "diags: {diags:?}");
        let kinds: Vec<SyntaxKind> = toks.iter().map(|t| t.kind).collect();
        for expected in [
            SyntaxKind::BangEq,
            SyntaxKind::MinusEq,
            SyntaxKind::StarEq,
            SyntaxKind::SlashEq,
            SyntaxKind::PipePipe,
            SyntaxKind::Semicolon,
            SyntaxKind::FloatLit,
            SyntaxKind::Comment,
        ] {
            assert!(kinds.contains(&expected), "missing {expected:?}");
        }
        // Check line & column tracking across newlines and UTF-8.
        let bang_eq = toks.iter().find(|t| t.kind == SyntaxKind::BangEq).unwrap();
        assert_eq!((bang_eq.line, bang_eq.col), (1, 3));
        let flt = toks
            .iter()
            .find(|t| t.kind == SyntaxKind::FloatLit)
            .unwrap();
        assert_eq!((flt.line, flt.col), (5, 1));
        let semi = toks
            .iter()
            .find(|t| t.kind == SyntaxKind::Semicolon)
            .unwrap();
        assert_eq!((semi.line, semi.col), (7, 13));
        // Unterminated interpolation newline inside string triggers error.
        let (_, bad_nl) = lex("\"a\nb\"", "nl.prpl");
        assert!(bad_nl.iter().any(|d| d.code == "E001"));
    }

    #[test]
    fn formatter_handles_blank_lines_angles_braces_and_unary_vs_binary_minus() {
        // Leading/trailing blank lines stripped; runs collapsed to 1 blank line.
        assert_eq!(
            format_source("\n\nlet a = 1\n\n\nlet b = 2\n\n"),
            "let a = 1\n\nlet b = 2\n"
        );
        assert_eq!(format_source(""), "");
        // Binary minus keeps spaces, unary minus stays tight; comparison < vs generic/unit <>.
        assert_eq!(
            format_source("let d = a-b\nlet u = -b\nlet c = a<b && x > y\n"),
            "let d = a - b\nlet u = -b\nlet c = a < b && x > y\n"
        );
        // Comparison < before = or { is not mistaken for generic angle bracket.
        assert_eq!(
            format_source("if a<b {\nprint(1)\n} else {\nprint(2)\n}\n"),
            "if a < b {\n    print(1)\n} else {\n    print(2)\n}\n"
        );
        // Inline record vs empty record, indexing vs list literal, nested closing brackets.
        assert_eq!(
            format_source("let r = {a: 1}\nlet e = {}\nlet x = xs[0]\nlet y = [1, 2]\n"),
            "let r = { a: 1 }\nlet e = {}\nlet x = xs[0]\nlet y = [1, 2]\n"
        );
        assert_eq!(
            format_source("fn g<T>(x: T): T {\n    let a = (\n        1\n    )\n    return x\n}\n"),
            "fn g<T>(x: T): T {\n    let a = (\n        1\n    )\n    return x\n}\n"
        );
        assert_eq!(format_source("let k = 2*3/4\n"), "let k = 2 * 3 / 4\n");
    }

    fn parse_ok(src: &str, file: &str) -> Program {
        let out = parse(src, file);
        assert!(out.diags.is_empty(), "diags: {:?}", out.diags);
        out.program
    }

    #[test]
    fn parser_ast_verifies_declarations_and_types() {
        use ast::{Item, Stmt, TypeExpr};
        let prog = parse_ok(
            "use `a\\nb\\tc\\r\\0\\\"d`\nexport let pi = 3\ntype Inter = A & B\ntype CheckT = int check(v => v > 0, `pos`)\n",
            "decls.prpl",
        );
        let Item::Use { path, .. } = &prog.items[0] else {
            panic!("expected use");
        };
        assert_eq!(path, "a\nb\tc\r\0\"d");
        let Item::Export { item, .. } = &prog.items[1] else {
            panic!("expected export");
        };
        assert!(matches!(item.as_ref(), Item::Stmt(Stmt::Let { .. })));
        let Item::TypeDecl(inter) = &prog.items[2] else {
            panic!("expected type decl");
        };
        assert!(matches!(&inter.ty, TypeExpr::Intersection(v) if v.len() == 2));
        let Item::TypeDecl(chk) = &prog.items[3] else {
            panic!("expected type decl");
        };
        let TypeExpr::Check { param, message, .. } = &chk.ty else {
            panic!("expected check");
        };
        assert_eq!((param.as_str(), message.as_str()), ("v", "pos"));
    }

    #[test]
    fn parser_ast_verifies_limits_arrays_and_generics() {
        use ast::{ArrayDim, Item, LimitBound, TypeArg, TypeExpr};
        let prog = parse_ok(
            "type LimI = int(-10, _)\ntype LimF = float(-1.5, 2.5)\ntype Arr = float[3, N]\ntype Gen = Box<int, -4, -2.5, `EUR`>\n",
            "decls2.prpl",
        );
        let ty_at = |i: usize| match &prog.items[i] {
            Item::TypeDecl(t) => &t.ty,
            _ => panic!("expected type decl at {i}"),
        };
        assert!(matches!(
            ty_at(0),
            TypeExpr::Limits {
                lo: Some(LimitBound::Int(-10)),
                hi: None,
                ..
            }
        ));
        let TypeExpr::Limits {
            lo: Some(LimitBound::Float(v)),
            ..
        } = ty_at(1)
        else {
            panic!("expected float limit");
        };
        assert!((*v + 1.5).abs() < 1e-9);
        assert!(matches!(
            ty_at(2),
            TypeExpr::Array { dims, .. }
                if matches!(dims.as_slice(), [ArrayDim::Fixed(3), ArrayDim::Named(n)] if n == "N")
        ));
        let TypeExpr::Named { args, .. } = ty_at(3) else {
            panic!("expected generic type");
        };
        assert!(matches!(
            args.as_slice(),
            [TypeArg::Type(_), TypeArg::Int(-4), TypeArg::Float(f), TypeArg::Text(s)]
                if (*f + 2.5).abs() < 1e-9 && s == "EUR"
        ));
    }

    #[test]
    fn parser_ast_verifies_fn_params_and_assign_ops() {
        use ast::{AssignOp, Item, Stmt};
        let prog = parse_ok(
            "fn id<T, N: int>(mut a: T, ...rest: int[]): T {\n    let mut x = 10\n    x -= 1\n    x *= 2\n    x /= 3\n    return a\n}\n",
            "assign.prpl",
        );
        let Item::FnDecl(f) = &prog.items[0] else {
            panic!("expected fn")
        };
        assert_eq!(f.tparams.len(), 2);
        assert!(f.params[0].is_mut && !f.params[0].is_rest);
        assert!(!f.params[1].is_mut && f.params[1].is_rest);
        let ops: Vec<AssignOp> = f
            .body
            .stmts
            .iter()
            .filter_map(|s| match s {
                Stmt::Assign { op, .. } => Some(*op),
                _ => None,
            })
            .collect();
        assert_eq!(ops, vec![AssignOp::Sub, AssignOp::Mul, AssignOp::Div]);
    }

    #[test]
    fn parser_ast_verifies_ops_and_null() {
        use ast::{BinOp, Expr, Item, Stmt, UnaryOp};
        let prog = parse_ok(
            "fn exprs() {\n    let a = 1 != 2\n    let b = 1 - 2\n    let c = 2 * 3 / 4 % 5\n    let d = !true\n    let e = null\n}\n",
            "ops.prpl",
        );
        let Item::FnDecl(f) = &prog.items[0] else {
            panic!("expected fn")
        };
        let val = |i: usize| match &f.body.stmts[i] {
            Stmt::Let { value, .. } => value,
            _ => panic!("expected let at {i}"),
        };
        assert!(matches!(val(0), Expr::Binary { op: BinOp::Ne, .. }));
        assert!(matches!(val(1), Expr::Binary { op: BinOp::Sub, .. }));
        let Expr::Binary {
            op: BinOp::Rem,
            left,
            ..
        } = val(2)
        else {
            panic!("expected rem");
        };
        let Expr::Binary {
            op: BinOp::Div,
            left: l2,
            ..
        } = left.as_ref()
        else {
            panic!("expected div");
        };
        assert!(matches!(l2.as_ref(), Expr::Binary { op: BinOp::Mul, .. }));
        assert!(matches!(
            val(3),
            Expr::Unary {
                op: UnaryOp::Not,
                ..
            }
        ));
        assert!(matches!(val(4), Expr::Null { .. }));
    }

    #[test]
    fn parser_ast_verifies_string_interpolations() {
        use ast::{Expr, Item, Stmt, StrPart};
        let src = r#"fn exprs() {
    let s = `a\nb\tc\r\0" { { k: 1 }.k } end`
    let empty = ``
}
"#;
        let out = parse(src, "interp.prpl");
        assert!(out.diags.is_empty(), "diags: {:?}", out.diags);
        let Item::FnDecl(f) = &out.program.items[0] else {
            panic!("expected fn")
        };
        let val = |i: usize| match &f.body.stmts[i] {
            Stmt::Let { value, .. } => value,
            _ => panic!("expected let at {i}"),
        };
        assert!(matches!(
            val(0),
            Expr::Str { parts, .. }
                if matches!(parts.as_slice(), [StrPart::Literal(a), StrPart::Interp(_), StrPart::Literal(b)]
                    if a == "a\nb\tc\r\0\" " && b == " end")
        ));
        assert!(matches!(
            val(1),
            Expr::Str { parts, .. }
                if matches!(parts.as_slice(), [StrPart::Literal(s)] if s.is_empty())
        ));
    }

    #[test]
    fn interpolation_preserves_escaped_unicode() {
        let out = parse(r"`\é\🙂\{1}`", "unicode.prpl");
        assert!(out.diags.is_empty(), "{:?}", out.diags);
        assert!(matches!(&out.program.items[..],
            [ast::Item::Stmt(ast::Stmt::Expr { expr: ast::Expr::Str { parts, .. }, .. })]
            if matches!(parts.as_slice(), [ast::StrPart::Literal(text)] if text == "é🙂{1}")));
    }

    #[test]
    fn interpolation_needs_exactly_one_expression() {
        for source in [r"`{}`", r"`a{ }b`", r"`{let x = 1}`", r"`{1; 2}`"] {
            assert!(
                parse(source, "bad.prpl")
                    .diags
                    .iter()
                    .any(|d| d.code == "E001"),
                "{source}"
            );
        }
        for source in [r"`\{}`", r"`{null}`", r"`{4 + 2}`"] {
            assert!(parse(source, "good.prpl").diags.is_empty(), "{source}");
        }
    }

    #[test]
    fn unterminated_multiline_interpolation_reports_its_opening() {
        let out = parse(
            r"`hello
{é`",
            "unicode.prpl",
        );
        assert!(out.diags.iter().any(|d| d.code == "E001" && d.line == 2));
        assert!(
            parse(
                r"`hello
{1}é`",
                "unicode.prpl"
            )
            .diags
            .is_empty()
        );
    }

    #[test]
    fn parser_ast_verifies_slices_and_patterns() {
        use ast::{Expr, IndexItem, Item, Pattern, Stmt};
        let src = r"fn pats(xs: int[]) {
    let sl = xs[1:3]
    let [p = 1, ...rest] = xs
    let { k: v = 2, ...more } = { k: 1, ...rest }
}
";
        let out = parse(src, "pats.prpl");
        assert!(out.diags.is_empty(), "diags: {:?}", out.diags);
        let Item::FnDecl(f) = &out.program.items[0] else {
            panic!("expected fn")
        };
        assert!(matches!(
            &f.body.stmts[0],
            Stmt::Let { value: Expr::Index { indices, .. }, .. }
                if matches!(
                    indices.as_slice(),
                    [IndexItem::Slice {
                        start: Some(_),
                        end: Some(_),
                        step: None,
                        inclusive: false
                    }]
                )
        ));
        assert!(matches!(
            &f.body.stmts[1],
            Stmt::Let { pat: Pattern::List(items), .. } if items.len() == 2
        ));
        assert!(matches!(
            &f.body.stmts[2],
            Stmt::Let { pat: Pattern::Record(fields), .. } if fields.len() == 2
        ));
    }

    #[test]
    fn parser_ast_verifies_or_actions_and_cap_auto() {
        use ast::{CapSpec, Expr, ForKind, Item, OrAction, Stmt};
        fn action(s: &Stmt) -> &OrAction {
            match s {
                Stmt::Let {
                    value: Expr::Or { action, .. },
                    ..
                } => action,
                _ => panic!("expected let or"),
            }
        }
        let src = r"fn flow(xs: int[]) {
    let r1 = xs[0] or return
    let r2 = xs[0] or return 1
    let r3 = xs[0] or exit
    let r4 = xs[0] or exit `boom`
    for x in xs cap auto {
        let r5 = xs[0] or skip
        let r6 = xs[0] or stop
    }
}
";
        let out = parse(src, "flow.prpl");
        assert!(out.diags.is_empty(), "diags: {:?}", out.diags);
        let Item::FnDecl(f) = &out.program.items[0] else {
            panic!("expected fn")
        };
        assert!(matches!(action(&f.body.stmts[0]), OrAction::Return(None)));
        assert!(matches!(
            action(&f.body.stmts[1]),
            OrAction::Return(Some(_))
        ));
        assert!(matches!(action(&f.body.stmts[2]), OrAction::Exit(None)));
        assert!(matches!(action(&f.body.stmts[3]), OrAction::Exit(Some(_))));
        let Stmt::Expr {
            expr:
                Expr::For {
                    kind:
                        ForKind::Each {
                            cap: Some(CapSpec::Auto),
                            ..
                        },
                    body,
                    ..
                },
            ..
        } = &f.body.stmts[4]
        else {
            panic!("expected for-cap-auto")
        };
        assert!(matches!(action(&body.stmts[0]), OrAction::Skip));
        assert!(matches!(action(&body.stmts[1]), OrAction::Stop));
    }

    #[test]
    fn parser_exercises_all_language_conformance_files() {
        fn walk(dir: &Path, acc: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("read dir") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    walk(&path, acc);
                } else if path.extension().and_then(|s| s.to_str()) == Some("prpl") {
                    acc.push(path);
                }
            }
        }
        let conf_dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/language/conformance");
        let mut files = Vec::new();
        walk(&conf_dir, &mut files);
        assert!(files.len() >= 150, "expected >=150 conformance files");
        for path in &files {
            let src = std::fs::read_to_string(path).expect("read");
            let out = parse(&src, &path.display().to_string());
            assert_eq!(out.cst.text().to_string(), src);
        }
    }

    #[test]
    fn task_17_1_raw_strings_and_slices() {
        // Unified backtick strings: single/multiline with escapes and interpolation
        let raw_src = "let r = `C:\\\\tmp\\\\\\{x}\\\\n\"ok\"`\n";
        let raw_out = parse(raw_src, "raw.prpl");
        assert!(raw_out.diags.is_empty(), "diags: {:?}", raw_out.diags);
        assert!(matches!(
            &raw_out.program.items[0],
            ast::Item::Stmt(ast::Stmt::Let {
                value: ast::Expr::Str { parts, .. },
                ..
            }) if matches!(parts.as_slice(), [ast::StrPart::Literal(s)] if s == "C:\\tmp\\{x}\\n\"ok\"")
        ));

        // Retired `arr[1...2]` slice rejected with helpful diagnostic
        let bad_slice = parse("let s = arr[1...2]\n", "bad_slice.prpl");
        assert!(
            bad_slice
                .diags
                .iter()
                .any(|d| d.code == "E001" && d.message.contains("..=")),
            "expected E001 for retired ... slice: {:?}",
            bad_slice.diags
        );

        // Unified `..` and `..=` slices and ranges + trailing-block `mem.limit`
        let ok_src = r"let a = arr[1..3]
let b = arr[1..=3]
let c = arr[..=2]
let d = arr[1..]
let r = mem.limit(14<MB>) {
    return 1..=5
}
";
        let ok_out = parse(ok_src, "ok.prpl");
        assert!(ok_out.diags.is_empty(), "diags: {:?}", ok_out.diags);
    }

    #[test]
    fn task_17_2_formatter_typography() {
        // Input-independent `Page<T>`, `9.81<m/s^2>`, slice `:`, `..=`, single-arg lambda,
        // continuation lines (`.method()`, `or`), and top-level blank lines.
        let messy = "fn a(): Page <T> {\nlet g = 9.81 <m / s ^ 2>\nlet s = xs[1 : 3]\nlet t = xs[1 ..= 2]\nlet ys = xs.map((x) => x * 2)\n.filter((x) => x > 1)\nlet z = load()\nor return\nreturn ys\n}\nfn b(): int {\nreturn 1\n}\n";
        let fmt1 = format_source(messy);
        for expected in [
            "fn a(): Page<T> {",
            "let g = 9.81<m/s^2>",
            "let s = xs[1:3]",
            "let t = xs[1..=2]",
            "let ys = xs.map(x => x * 2)",
            "        .filter(x => x > 1)",
            "        or return",
            "}\n\nfn b(): int {",
        ] {
            assert!(fmt1.contains(expected), "missing `{expected}` in:\n{fmt1}");
        }
        assert_eq!(format_source(&fmt1), fmt1, "formatter must be idempotent");
    }

    proptest! {
        #[test]
        fn lexer_tokens_concatenate_to_exact_input(s in "[a-zA-Z0-9_ \t\n+\\-*/=<>!()\\[\\]{},.:?@#]*") {
            let (toks, _) = lex(&s, "prop.prpl");
            let rebuilt: String = toks.iter().map(|t| t.text.as_str()).collect();
            prop_assert_eq!(rebuilt, s);
        }

        #[test]
        fn formatter_is_idempotent_on_valid_let_programs(n in -1000i64..1000, m in 1i64..1000) {
            let src = format!("let x = {n} + {m}\nprint(`{{x}}`)\n");
            let once = format_source(&src);
            let twice = format_source(&once);
            prop_assert_eq!(once, twice);
        }
    }
}
