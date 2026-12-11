//! Targeted mutation-killing tests for `prpl-pir` (`lib.rs`, `ssa.rs`, `schemata.rs`, `validator.rs`).

use prpl_check::{FieldInfo, RecordSchema, Ty, WaitKind, check_program};
use prpl_pir::{
    BlockId, PirExpr, PirModule, PirStmt, SsaInst, SsaModule, SsaTerminator, StreamFormat, ValueId,
    instrument_mutant_schemata, lower_program, lower_stream_validator, lower_to_ssa, pir_verify,
    validate_csv_streaming_zero_alloc, verify_ssa_module,
};
use prpl_syntax::ast::BinOp;
use prpl_syntax::parse;

#[test]
fn pir_lowering_and_verifier_exact_structure() {
    let src = r#"
@align(16)
type Rec = {
    name: text(1, 20)
    age: int(0, 150)
}
@allow_unsafe("ffi")
extern fn c_ext(a: int(0, 10), xs: int[]): float
fn may_if(c: bool): void {
    if c { yield 1 }
}
fn may_loop(): void {
    for i in 0..2 { yield i }
}
fn exprs(xs: int[]): bool {
    let f = 1.5
    let b = true
    let u = -1
    let e = xs[0]
    let d = e or 7
    let eq = d == 7
    let _ = f
    let _ = b
    let _ = u
    return eq
}
@doc("doc/sec")
test "t1" {
    print("hello")
    assert(1 == 1, "ok")
}
let people = read("p.csv") as Rec[] or exit "bad-csv"
let n = len(people)
for p in people { print(p.age) }
mem.limit(512, () => 42)
let _ = n
"#;
    let parsed = parse(src, "full.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "full.prpl");
    let pir = lower_program(&parsed.program, &checked);
    assert!(pir_verify(&pir).is_ok());

    assert_eq!(pir.record_aligns.get("Rec"), Some(&16));
    assert_eq!(pir.externs[0].params[0], ("a".to_owned(), Ty::Int));
    assert_eq!(
        pir.externs[0].params[1],
        ("xs".to_owned(), Ty::List(Box::new(Ty::Int)))
    );
    assert_eq!(pir.externs[0].ret, Ty::Float);
    assert_eq!(pir.functions[0].wait_kind, WaitKind::MayWait);
    assert_eq!(pir.functions[1].wait_kind, WaitKind::MayWait);
    assert_eq!(pir.functions[2].wait_kind, WaitKind::Sync);

    assert_exprs_body(&pir.functions[2].body);
    assert_main_and_tests(&pir);
    assert_nested_verify_rejects(&pir);
}

fn assert_exprs_body(body: &[PirStmt]) {
    assert!(matches!(
        &body[0],
        PirStmt::Let {
            value: PirExpr::Float(_),
            ..
        }
    ));
    assert!(matches!(
        &body[1],
        PirStmt::Let {
            value: PirExpr::Bool(true),
            ..
        }
    ));
    assert!(matches!(
        &body[2],
        PirStmt::Let {
            value: PirExpr::Unary { .. },
            ..
        }
    ));
    assert!(matches!(
        &body[3],
        PirStmt::Let {
            value: PirExpr::Index { ty: Ty::Int, .. },
            ..
        }
    ));
    assert!(matches!(
        &body[4],
        PirStmt::Let {
            value: PirExpr::OrElse { fallback, .. },
            ..
        } if matches!(fallback.as_ref(), PirExpr::Int(7))
    ));
    assert!(matches!(&body[5], PirStmt::Let { ty: Ty::Bool, .. }));
}

fn assert_main_and_tests(pir: &PirModule) {
    assert_eq!(pir.tests.len(), 1);
    assert_eq!(pir.tests[0].doc_path.as_deref(), Some("doc/sec"));
    assert!(matches!(&pir.tests[0].body[0], PirStmt::Print(p) if !p.is_empty()));
    assert!(matches!(&pir.tests[0].body[1], PirStmt::Assert { .. }));
    assert!(matches!(
        &pir.main_stmts[0],
        PirStmt::LoadCsv { exit_msg, .. } if exit_msg == "bad-csv"
    ));
    assert!(matches!(
        &pir.main_stmts[1],
        PirStmt::Let {
            value: PirExpr::ListLen(name),
            ..
        } if name == "people"
    ));
    assert!(matches!(
        &pir.main_stmts[3],
        PirStmt::MemLimit { limit_bytes: 512, body } if !body.is_empty()
    ));
}

fn assert_nested_verify_rejects(pir: &PirModule) {
    let ghost = PirStmt::LoadCsv {
        var_name: "g".to_owned(),
        record_name: "Missing".to_owned(),
        path: "x.csv".to_owned(),
        exit_msg: "x".to_owned(),
    };
    let mut bad_if = pir.clone();
    bad_if.main_stmts.push(PirStmt::If {
        cond: PirExpr::Bool(true),
        then_body: vec![ghost.clone()],
        else_body: Vec::new(),
    });
    assert!(pir_verify(&bad_if).is_err());

    let mut bad_for = pir.clone();
    bad_for.main_stmts.push(PirStmt::ForRange {
        var: "i".to_owned(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(1),
        body: vec![ghost],
    });
    assert!(pir_verify(&bad_for).is_err());
}

#[test]
fn ssa_instructions_terminators_regions_and_negative_verifier_cases() {
    let src = "
type Mix = {
    a: bool
    b: int
    c: bool
}
fn work(n: int): int {
    let mut i = 0
    for i < n {
        if i == 1 { print(i) }
        i += 1
    }
    for j in 0..2 cap 2 { yield j }
    mem.limit(64, () => { let _ = 5 })
    return i
}
";
    let parsed = parse(src, "s.prpl");
    let checked = check_program(&parsed.program, "s.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let ssa = lower_to_ssa(&pir);
    assert!(verify_ssa_module(&ssa).is_ok());

    let mix = &ssa.layouts["Mix"];
    assert_eq!(mix.size, 16);
    assert_eq!(mix.align, 8);
    assert_eq!(mix.fields[0], ("b".to_owned(), 0, 8));
    assert_eq!(mix.fields[1], ("a".to_owned(), 8, 1));
    assert_eq!(mix.fields[2], ("c".to_owned(), 9, 1));

    let f = &ssa.functions[0];
    assert!(f.arena.get(ValueId(0)).is_some());
    assert!(f.region_parents.len() >= 3);
    assert!(
        f.arena
            .values
            .iter()
            .any(|v| matches!(v.inst, SsaInst::Yield(_)))
    );
    assert!(
        f.arena
            .values
            .iter()
            .any(|v| matches!(v.inst, SsaInst::Print(_)))
    );
    assert!(f.arena.values.iter().any(|v| {
        matches!(v.inst, SsaInst::ConstInt(0)) && v.bounds.as_ref().is_some_and(|b| !b.non_zero)
    }));
    assert!(f.arena.values.iter().any(|v| {
        matches!(v.inst, SsaInst::ConstInt(5)) && v.bounds.as_ref().is_some_and(|b| b.non_zero)
    }));
    assert!(
        f.blocks
            .iter()
            .any(|b| matches!(b.term, SsaTerminator::Branch { .. }))
    );
    assert_ssa_negative_checks(&ssa);
}

fn assert_ssa_negative_checks(ssa: &SsaModule) {
    let mut ok64 = ssa.clone();
    ok64.functions[0].defer_count = 64;
    assert!(verify_ssa_module(&ok64).is_ok());

    let mut bad_bin = ssa.clone();
    bad_bin.functions[0].arena.values[0].inst = SsaInst::Binary {
        op: BinOp::Add,
        lhs: ValueId(0),
        rhs: ValueId(0),
    };
    assert!(verify_ssa_module(&bad_bin).is_err());

    let mut bad_call = ssa.clone();
    bad_call.functions[0].arena.values[0].inst = SsaInst::Call {
        callee: "x".to_owned(),
        args: vec![ValueId(0)],
    };
    assert!(verify_ssa_module(&bad_call).is_err());

    let mut bad_br1 = ssa.clone();
    bad_br1.functions[0].blocks[0].term = SsaTerminator::Branch {
        cond: ValueId(999),
        then_bb: BlockId(0),
        else_bb: BlockId(0),
    };
    assert!(verify_ssa_module(&bad_br1).is_err());

    let mut bad_br2 = ssa.clone();
    bad_br2.functions[0].blocks[0].term = SsaTerminator::Branch {
        cond: ValueId(0),
        then_bb: BlockId(0),
        else_bb: BlockId(999),
    };
    assert!(verify_ssa_module(&bad_br2).is_err());

    let mut bad_ret = ssa.clone();
    bad_ret.functions[0].blocks[0].term = SsaTerminator::Return(Some(ValueId(999)));
    assert!(verify_ssa_module(&bad_ret).is_err());
}

#[test]
fn schemata_and_streaming_validator_all_branches_and_boundaries() {
    let src = "
fn f(x: int): int { return x }
fn m(xs: int[]): int {
    mem.limit(64, () => {
        let a = -(1 + 2)
        let b = f(3 + 4)
        let c = xs[5 - 1]
        let d = (6 + 7) or (8 - 9)
        let _ = a + b + c + d
    })
    return 0
}
";
    let parsed = parse(src, "sch.prpl");
    let checked = check_program(&parsed.program, "sch.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let plan = instrument_mutant_schemata(&pir);
    assert_eq!(plan.mutants.len(), 8);
    assert_eq!(plan.mutants[0].id, 1);
    assert_eq!(plan.mutants[1].id, 2);
    assert_eq!(plan.mutants[2].id, 3);

    let schema = RecordSchema {
        name: "Row".to_owned(),
        fields: vec![
            FieldInfo {
                name: "i".to_owned(),
                ty: Ty::Int,
                min_bound: Some(1),
                max_bound: Some(10),
                default_text: None,
                default_int: None,
            },
            FieldInfo {
                name: "f".to_owned(),
                ty: Ty::Float,
                min_bound: None,
                max_bound: None,
                default_text: None,
                default_int: None,
            },
            FieldInfo {
                name: "b".to_owned(),
                ty: Ty::Bool,
                min_bound: None,
                max_bound: None,
                default_text: None,
                default_int: None,
            },
            FieldInfo {
                name: "t".to_owned(),
                ty: Ty::Text,
                min_bound: Some(2),
                max_bound: Some(4),
                default_text: None,
                default_int: None,
            },
        ],
    };
    let vplan = lower_stream_validator(&schema, StreamFormat::Csv);
    assert_eq!(vplan.ops[0].ty, "int");
    assert_eq!(vplan.ops[1].ty, "float");
    assert_eq!(vplan.ops[2].ty, "bool");
    assert_eq!(vplan.ops[3].ty, "text");

    let ok_csv = "i,f,b,t\n1,1.5,true,ab\n10,2.5,false,abcd\n";
    let stats = validate_csv_streaming_zero_alloc(&vplan, ok_csv).unwrap();
    assert_eq!(stats.rows_validated, 2);
    assert_eq!(stats.extra_allocations, 0);

    assert!(validate_csv_streaming_zero_alloc(&vplan, "i,f,b,t\n0,1.0,true,ab\n").is_err());
    assert!(validate_csv_streaming_zero_alloc(&vplan, "i,f,b,t\n11,1.0,true,ab\n").is_err());
    assert!(validate_csv_streaming_zero_alloc(&vplan, "i,f,b,t\n5,nope,true,ab\n").is_err());
    assert!(validate_csv_streaming_zero_alloc(&vplan, "i,f,b,t\n5,1.0,yes,ab\n").is_err());
    assert!(validate_csv_streaming_zero_alloc(&vplan, "i,f,b,t\n5,1.0,true,a\n").is_err());
    assert!(validate_csv_streaming_zero_alloc(&vplan, "i,f,b,t\n5,1.0,true,abcde\n").is_err());
    assert!(validate_csv_streaming_zero_alloc(&vplan, "i,f,b\n5,1.0,true\n").is_err());
}
