//! OCaml/Swift-style `parse -> fmt -> parse` AST idempotence, `PirModule` verification,
//! and SSA round-trip determinism suite (`Task 14.7`).

#![forbid(unsafe_code)]

use prpl_check::check_program;
use prpl_pir::{lower_program, lower_to_ssa, pir_verify, render_ssa_module, verify_ssa_module};
use prpl_syntax::{format_source, parse};

const CORPUS: &[(&str, &str)] = &[
    (
        "arith_and_control",
        "fn step(x: int, y: int): int {\n\
             let mut acc = x + y\n\
             for i in 0..6 {\n\
                 if i == 2 { skip }\n\
                 acc += i * 3\n\
             }\n\
             return acc\n\
         }\n\
         print(step(4, 5))\n",
    ),
    (
        "enum_and_record",
        "enum Mode { Fast(int), Safe(int) }\n\
         fn eval_mode(m: Mode): int {\n\
             if m is Mode.Fast(n) { return n * 2 }\n\
             if m is Mode.Safe(n) { return n + 1 }\n\
             return 0\n\
         }\n\
         let rec = { a: eval_mode(Mode.Fast(7)), b: eval_mode(Mode.Safe(9)) }\n\
         print(rec.a + rec.b)\n",
    ),
    (
        "closures_and_defer",
        "fn run(x: int): int {\n\
             defer print(`cleanup`)\n\
             let f = (v) => v * 4 - 1\n\
             return f(x)\n\
         }\n\
         print(run(11))\n",
    ),
    (
        "recursion_and_lists",
        "fn sum_down(n: int, acc: int): int {\n\
             if n <= 0 { return acc }\n\
             return sum_down(n - 1, acc + n)\n\
         }\n\
         let xs = [sum_down(3, 0), sum_down(5, 0), sum_down(7, 0)]\n\
         print(xs[0] + xs[1] + xs[2])\n",
    ),
];

#[test]
fn parse_format_parse_ast_idempotence() {
    for (name, src) in CORPUS {
        let p1 = parse(src, name);
        assert!(p1.diags.is_empty(), "{name} initial parse: {:?}", p1.diags);

        let fmt1 = format_source(src);
        let fmt2 = format_source(&fmt1);
        assert_eq!(fmt1, fmt2, "{name} formatter not idempotent");

        let p2 = parse(&fmt1, name);
        assert!(
            p2.diags.is_empty(),
            "{name} post-format parse: {:?}",
            p2.diags
        );
        assert_eq!(
            p1.program.items.len(),
            p2.program.items.len(),
            "{name} item count changed after parse -> fmt -> parse"
        );
    }
}

#[test]
fn pir_verify_and_ssa_lowering_roundtrip_are_deterministic() {
    for (name, src) in CORPUS {
        let p1 = parse(src, name);
        let c1 = check_program(&p1.program, name);
        assert!(c1.diags.is_empty(), "{name} check1: {:?}", c1.diags);
        let pir1 = lower_program(&p1.program, &c1);
        pir_verify(&pir1).unwrap_or_else(|e| panic!("{name} pir_verify(1) failed: {e}"));

        let ssa1 = lower_to_ssa(&pir1);
        verify_ssa_module(&ssa1).unwrap_or_else(|e| panic!("{name} verify_ssa(1) failed: {e}"));
        let rendered1 = render_ssa_module(&ssa1);

        // Re-parse formatted source, re-lower to PIR + SSA, and assert identical SSA rendering.
        let formatted = format_source(src);
        let p2 = parse(&formatted, name);
        let c2 = check_program(&p2.program, name);
        assert!(c2.diags.is_empty(), "{name} check2: {:?}", c2.diags);
        let pir2 = lower_program(&p2.program, &c2);
        pir_verify(&pir2).unwrap_or_else(|e| panic!("{name} pir_verify(2) failed: {e}"));

        let ssa2 = lower_to_ssa(&pir2);
        verify_ssa_module(&ssa2).unwrap_or_else(|e| panic!("{name} verify_ssa(2) failed: {e}"));
        let rendered2 = render_ssa_module(&ssa2);

        assert_eq!(
            rendered1, rendered2,
            "{name} SSA rendering diverged across parse -> fmt -> parse -> PIR -> SSA"
        );
        assert_eq!(
            pir1.functions.len(),
            pir2.functions.len(),
            "{name} PirModule fn count mismatch"
        );
        assert_eq!(
            pir1.main_stmts.len(),
            pir2.main_stmts.len(),
            "{name} PirModule main_stmts count mismatch"
        );
    }
}
