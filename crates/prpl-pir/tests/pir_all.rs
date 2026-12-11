//! Comprehensive tests for `prpl-pir` (Tasks 6.1–6.4):
//! arena SSA IR, `pir_verify`, `insta` snapshot, prototype conformance lowering,
//! zero-extra-allocation streaming `as` validator, mutant schemata, and `OTel` pass spans.

use prpl_check::{WaitKind, check_program};
use prpl_pir::{
    BlockId, PassTracer, PirStmt, RegionId, SsaInst, SsaTerminator, StreamFormat, TaintTag,
    ValueId, count_required_fields, instrument_mutant_schemata, lower_program,
    lower_stream_validator, lower_to_ssa, mutant_binop_pair, pir_verify, render_ssa_module,
    validate_csv_streaming_zero_alloc, verify_ssa_module,
};
use prpl_syntax::ast::BinOp;
use prpl_syntax::parse;
use std::fs;
use std::path::PathBuf;

#[test]
fn ssa_lowering_verifier_layouts_and_inline_snapshot() {
    let src = r#"
@pack
type Header = {
    flag: bool
    id: int
}

type Padded = {
    flag: bool
    id: int
}

fn compute(x: int): int {
    defer print("done")
    let mut acc = 0
    for i in 0..x {
        if i > 2 {
            acc += i
        }
    }
    return acc
}

print(compute(5))
"#;
    let parsed = parse(src, "snap.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "snap.prpl");
    let pir = lower_program(&parsed.program, &checked);
    assert!(pir_verify(&pir).is_ok());

    let ssa = lower_to_ssa(&pir);
    assert!(verify_ssa_module(&ssa).is_ok());
    assert!(ssa.layouts["Header"].packed);
    assert_eq!(ssa.layouts["Header"].size, 9);
    assert!(!ssa.layouts["Padded"].packed);
    assert_eq!(ssa.layouts["Padded"].align, 8);
    assert_eq!(ssa.layouts["Padded"].size, 16);

    let rendered = render_ssa_module(&ssa);
    insta::assert_snapshot!(rendered.lines().take(12).collect::<Vec<_>>().join("\n"), @r#"
    layout @pack Header size=9 align=1
    layout Padded size=16 align=8
    fn compute [Sync] -> Int (defers=1) {
      bb0 (r0):
        v0: Int [Clean] = Param { index: 0, name: "x" }
        v1: Text [Clean] = ConstText("done")
        v2: Void [Clean] = Call { callee: "print", args: [ValueId(1)] }
        v3: Void [Clean] = RegisterDefer { slot: 0, action: ValueId(2) }
        v4: Int [Clean] = ConstInt(0)
        v5: Int [Clean] = StoreVar { name: "acc", val: ValueId(4) }
        v6: Int [Clean] = ConstInt(0)
        v7: Int [Clean] = StoreVar { name: "i", val: ValueId(6) }
    "#);
}

#[test]
fn ssa_verifier_rejects_corrupted_ir() {
    let parsed = parse("fn f(): int { return 1 }", "v.prpl");
    let checked = check_program(&parsed.program, "v.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let base = lower_to_ssa(&pir);
    assert!(verify_ssa_module(&base).is_ok());

    // Duplicate function
    let mut dup = base.clone();
    dup.functions.push(base.functions[0].clone());
    assert!(verify_ssa_module(&dup).is_err());

    // Too many defers (> 64)
    let mut defers = base.clone();
    defers.functions[0].defer_count = 65;
    assert!(verify_ssa_module(&defers).is_err());

    // Out-of-range jump target
    let mut bad_jmp = base.clone();
    bad_jmp.functions[0].blocks[0].term = SsaTerminator::Jump(BlockId(99));
    assert!(verify_ssa_module(&bad_jmp).is_err());

    // Unknown region ID
    let mut bad_reg = base.clone();
    bad_reg.functions[0].blocks[0].region = RegionId(42);
    assert!(verify_ssa_module(&bad_reg).is_err());

    // SSA dominance violation (v0 referencing v0)
    let mut bad_dom = base.clone();
    bad_dom.functions[0].arena.values[0].inst = SsaInst::Unary {
        op: prpl_syntax::ast::UnaryOp::Neg,
        val: ValueId(0),
    };
    assert!(verify_ssa_module(&bad_dom).is_err());

    // PIR unknown record error
    let mut bad_pir = pir;
    bad_pir.main_stmts.push(PirStmt::LoadCsv {
        var_name: "xs".to_owned(),
        record_name: "Ghost".to_owned(),
        path: "a.csv".to_owned(),
        exit_msg: "no".to_owned(),
    });
    assert!(pir_verify(&bad_pir).is_err());
}

#[test]
fn lowering_covers_level2_and_level3_constructs_and_all_prototype_examples() {
    let src = r#"
@allow_unsafe("ffi")
extern fn c_abs(x: int): int

fn stream_gen(n: int): yield int {
    let mut i = 0
    for i < n {
        yield i
        i += 1
    }
}

fn parallel_work(): void {
    for i in 0..4 cap 2 {
        yield i
    }
    mem.limit(4096, () => {
        let _ = env("HOME")
    })
}
"#;
    let parsed = parse(src, "l3.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "l3.prpl");
    let pir = lower_program(&parsed.program, &checked);
    assert!(pir_verify(&pir).is_ok());
    assert_eq!(pir.externs.len(), 1);
    assert_eq!(pir.externs[0].name, "c_abs");

    let ssa = lower_to_ssa(&pir);
    assert_eq!(ssa.functions[0].wait_kind, WaitKind::MayWait);
    assert_eq!(ssa.functions[1].wait_kind, WaitKind::MayWait);
    assert!(
        ssa.functions[1]
            .arena
            .values
            .iter()
            .any(|v| v.taint == TaintTag::Tainted)
    );

    // Verify pir_verify passes on every prototype example and conformance case!
    let proto_root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../prototype/PRPL-Draft-6-E2E-v7/PRPL");
    let mut verified_count = 0usize;
    for dir in [
        proto_root.join("examples"),
        proto_root.join("conformance/cases"),
    ] {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("prpl") {
                let text = fs::read_to_string(&p).unwrap();
                let parsed_file = parse(&text, &p.display().to_string());
                if parsed_file.diags.is_empty() {
                    let chk = check_program(&parsed_file.program, &p.display().to_string());
                    let m = lower_program(&parsed_file.program, &chk);
                    pir_verify(&m)
                        .unwrap_or_else(|e| panic!("pir_verify failed for {}: {e}", p.display()));
                    verified_count += 1;
                }
            }
        }
    }
    assert!(
        verified_count >= 50,
        "expected >=50 verified prototype files, got {verified_count}"
    );
}

#[test]
fn streaming_validator_zero_extra_allocations_and_field_paths() {
    let src = r#"
type Person = {
    name: text(1, 20)
    age: int(0, 150)
    city: text = "unknown"
}
"#;
    let parsed = parse(src, "p.prpl");
    let checked = check_program(&parsed.program, "p.prpl");
    let schema = &checked.records["Person"];
    assert_eq!(count_required_fields(&schema.fields), 2);

    let plan = lower_stream_validator(schema, StreamFormat::Csv);
    let ok_csv = "name,age,city\nAda,36,London\nBob,25,\n";
    let stats = validate_csv_streaming_zero_alloc(&plan, ok_csv).unwrap();
    assert_eq!(stats.rows_validated, 2);
    assert_eq!(stats.extra_allocations, 0);

    let bad_age = "name,age,city\nAda,36,London\nBad,200,Paris\n";
    let err = validate_csv_streaming_zero_alloc(&plan, bad_age).unwrap_err();
    assert_eq!(err.field_path, "[1].age");
    assert_eq!(err.message, "above upper limit");

    let missing_name = "name,age\n,30\n";
    let err2 = validate_csv_streaming_zero_alloc(&plan, missing_name).unwrap_err();
    assert_eq!(err2.field_path, "[0].name");
    assert_eq!(err2.message, "missing required field");
}

#[test]
fn mutant_schemata_and_otel_pass_tracer() {
    let src = "
fn calc(a: int, b: int): int {
    if a == b {
        return a + b
    }
    return a - b
}
";
    let mut tracer = PassTracer::default();
    let parsed = tracer.trace("prpl.parse", || parse(src, "m.prpl"));
    let checked = tracer.trace("prpl.check", || check_program(&parsed.program, "m.prpl"));
    let pir = tracer.trace("prpl.pir.lower", || {
        lower_program(&parsed.program, &checked)
    });
    tracer.record("prpl.pir.verify", 12, pir_verify(&pir).is_ok());

    let plan = instrument_mutant_schemata(&pir);
    assert_eq!(plan.mutants.len(), 3);
    assert_eq!(plan.mutants[0].id, 1);
    assert_eq!(plan.mutants[0].original, "==");
    assert_eq!(plan.mutants[0].replacement, "!=");
    assert_eq!(mutant_binop_pair(BinOp::Add), Some(("+", "-")));

    assert_eq!(tracer.spans().len(), 4);
    let otlp = tracer.to_otlp_json();
    assert!(otlp.contains("resourceSpans"));
    assert!(otlp.contains("prpl.pir.lower"));

    // Cover schemata traversal over loops, calls, unary, and all operator pairs
    let rich = "
fn rich(n: int): int {
    let mut s = 0
    for i in 0..n {
        if i != 1 && i <= 5 {
            s += i * 2
        }
    }
    let mut k = 0
    for k < 2 {
        k += 1
    }
    return -s
}
";
    let rp = parse(rich, "r.prpl");
    let rc = check_program(&rp.program, "r.prpl");
    let rpir = lower_program(&rp.program, &rc);
    let rplan = instrument_mutant_schemata(&rpir);
    assert!(rplan.mutants.len() >= 4);
    assert_eq!(mutant_binop_pair(BinOp::Sub), Some(("-", "+")));
    assert_eq!(mutant_binop_pair(BinOp::Mul), Some(("*", "/")));
    assert_eq!(mutant_binop_pair(BinOp::Ne), Some(("!=", "==")));
    assert_eq!(mutant_binop_pair(BinOp::Lt), Some(("<", "<=")));
    assert_eq!(mutant_binop_pair(BinOp::Le), Some(("<=", "<")));
    assert_eq!(mutant_binop_pair(BinOp::Gt), Some((">", ">=")));
    assert_eq!(mutant_binop_pair(BinOp::Ge), Some((">=", ">")));
    assert_eq!(mutant_binop_pair(BinOp::And), None);
}
