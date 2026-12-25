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
fn nested_limits_keep_their_own_schema() {
    let src = "type T = { data: { tags: text(1,3)[], n: int(0,9)? } }";
    let parsed = parse(src, "schema.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "schema.prpl");
    let module = lower_program(&parsed.program, &checked);
    let inner = &module.type_checks[&module.type_checks["T"].fields[0].base];
    for (field, suffix, base, low, high) in [(0, "[]", "text", 1, 3), (1, "?", "int", 0, 9)] {
        let nested = inner.fields[field].base.strip_suffix(suffix).unwrap();
        let validator = &module.type_checks[nested];
        assert_eq!(validator.base, base);
        let Some((Some(prpl_pir::PirBound::Int(min)), Some(prpl_pir::PirBound::Int(max)), None)) =
            validator.limits
        else {
            panic!("missing nested bounds")
        };
        assert_eq!((min, max), (low, high));
    }
}

#[test]
fn pir_lowering_and_verifier_exact_structure() {
    let src = r"
@align(16)
type Rec = {
    name: text(1, 20)
    age: int(0, 150)
}
@allow_unsafe(`ffi`)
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
@doc(`doc/sec`)
test `t1` {
    print(`hello`)
    assert(1 == 1, `ok`)
}
let people = read(`p.csv`) as Rec[] or exit `bad-csv`
let n = len(people)
for p in people { print(p.age) }
mem.limit(512, () => 42)
let _ = n
";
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
    assert_main_load_and_limit(&pir.main_stmts);
}

fn assert_main_load_and_limit(stmts: &[PirStmt]) {
    assert!(matches!(
        &stmts[0],
        PirStmt::LoadCsv { exit_msg, .. } if exit_msg == "bad-csv"
    ));
    assert!(matches!(
        &stmts[1],
        PirStmt::Let {
            value: PirExpr::ListLen(name),
            ..
        } if name == "people"
    ));
    assert!(matches!(
        &stmts[3],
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
        inclusive: false,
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
    assert_streaming_validator_branches();
}

fn assert_streaming_validator_branches() {
    let schema = RecordSchema {
        name: "Row".to_owned(),
        fields: vec![
            FieldInfo {
                guard_scalar: None,
                optional: false,
                name: "i".to_owned(),
                ty: Ty::Int,
                min_bound: Some(1),
                max_bound: Some(10),
                default_text: None,
                default_int: None,
                default_bool: None,
                default_float_bits: None,
            },
            FieldInfo {
                guard_scalar: None,
                optional: false,
                name: "f".to_owned(),
                ty: Ty::Float,
                min_bound: None,
                max_bound: None,
                default_text: None,
                default_int: None,
                default_bool: None,
                default_float_bits: None,
            },
            FieldInfo {
                guard_scalar: None,
                optional: false,
                name: "b".to_owned(),
                ty: Ty::Bool,
                min_bound: None,
                max_bound: None,
                default_text: None,
                default_int: None,
                default_bool: None,
                default_float_bits: None,
            },
            FieldInfo {
                guard_scalar: None,
                optional: false,
                name: "t".to_owned(),
                ty: Ty::Text,
                min_bound: Some(2),
                max_bound: Some(4),
                default_text: None,
                default_int: None,
                default_bool: None,
                default_float_bits: None,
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

    let bad_csvs = [
        "i,f,b,t\n0,1.0,true,ab\n",
        "i,f,b,t\n11,1.0,true,ab\n",
        "i,f,b,t\n5,nope,true,ab\n",
        "i,f,b,t\n5,1.0,yes,ab\n",
        "i,f,b,t\n5,1.0,true,a\n",
        "i,f,b,t\n5,1.0,true,abcde\n",
        "i,f,b\n5,1.0,true\n",
    ];
    for csv in bad_csvs {
        assert!(validate_csv_streaming_zero_alloc(&vplan, csv).is_err());
    }
}

#[test]
fn scalar_c_types_type_checks_limits_and_type_args() {
    let src = r"
type AllWidths = {
    a: u8
    b: i8
    c: u16
    d: i16
    e: u32
    f: i32
    g: u64
    h: i64
    i: usize
    j: isize
    k: f32
    l: f64
    m: bool
    n: text
    o: int(0, 10)
}
type Even = int check(n => n % 2 == 0, `even`)
type Pct = float(0.0, 100.0, `pct range`)
type Money<currency: text> = {
    cents: int(0, _)
    currency: text
} check(m => m.currency == currency, `bad cur`)
let x = `4` as Even or 0
let y = `{}` as Money<`EUR`> or 0
let z = `5` as int(1, 9) or 0
let p: float(0.5, 9.5) = 2.0
";
    let parsed = parse(src, "w.prpl");
    let checked = check_program(&parsed.program, "w.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let expected = [
        ("a", "uint8_t"),
        ("b", "int8_t"),
        ("c", "uint16_t"),
        ("d", "int16_t"),
        ("e", "uint32_t"),
        ("f", "int32_t"),
        ("g", "uint64_t"),
        ("h", "int64_t"),
        ("i", "size_t"),
        ("j", "intptr_t"),
        ("k", "float"),
        ("l", "double"),
        ("m", "bool"),
        ("n", "const char *"),
        ("o", "int64_t"),
    ];
    for (fname, cty) in expected {
        assert_eq!(
            pir.record_field_c_types
                .get(&("AllWidths".to_owned(), fname.to_owned()))
                .map(String::as_str),
            Some(cty),
            "field {fname}"
        );
    }
    assert_type_check_lowering(&pir);
}

fn assert_type_check_lowering(pir: &prpl_pir::PirModule) {
    use prpl_pir::PirBound::{Float, Int};
    let even = &pir.type_checks["Even"];
    assert_eq!(even.base, "int");
    assert_eq!(even.check.as_ref().unwrap().2, "even");
    let pct = &pir.type_checks["Pct"];
    assert_eq!(
        pct.limits,
        Some((
            Some(Float(0.0)),
            Some(Float(100.0)),
            Some("pct range".to_owned())
        ))
    );
    let money = &pir.type_checks["Money"];
    assert_eq!(money.base, "record");
    assert_eq!(money.type_params, vec!["currency".to_owned()]);
    assert_eq!(money.fields[0].limits, Some((Some(Int(0)), None, None)));
    assert_type_check_main_stmts(&pir.main_stmts);
}

fn assert_type_check_main_stmts(stmts: &[PirStmt]) {
    let PirStmt::Let {
        value: PirExpr::OrElse { left: left1, .. },
        ..
    } = &stmts[1]
    else {
        panic!("expected Let(OrElse) at main_stmts[1]");
    };
    assert!(
        matches!(left1.as_ref(), PirExpr::As { target_name, type_args, .. } if target_name == "Money" && type_args == &["EUR"])
    );

    let PirStmt::Let {
        value: PirExpr::OrElse { left: left2, .. },
        ..
    } = &stmts[2]
    else {
        panic!("expected Let(OrElse) at main_stmts[2]");
    };
    assert!(matches!(
        left2.as_ref(),
        PirExpr::As {
            limits: Some((
                Some(prpl_pir::PirBound::Int(1)),
                Some(prpl_pir::PirBound::Int(9)),
                None
            )),
            ..
        }
    ));

    assert!(matches!(
        &stmts[3],
        PirStmt::Let {
            value: PirExpr::CheckRange { lo: Some(prpl_pir::PirBound::Float(lo)), hi: Some(prpl_pir::PirBound::Float(hi)), .. },
            ..
        } if (*lo - 0.5).abs() < 1e-9 && (*hi - 9.5).abs() < 1e-9
    ));
}

#[test]
fn decorators_wait_kind_patterns_and_verify_negative_edges() {
    use prpl_check::WaitKind;
    let src = r"
use `std/http`
@decorator
fn wrap(f: fn(): int): fn(): int { return f }
@isolate
@stage(`train`)
@wrap
@idempotent
fn staged(): int { return 1 }
fn waits_sleep(): int { sleep(1); return 1 }
fn waits_http(): int { let _ = http.get(`u`); return 1 }
fn waits_or(): int { return (sleep(1) or 0) + 1 }
fn waits_unary(): bool { return !(sleep(1) is null) }
fn waits_as(): int { return (sleep(1) as int) or 0 }
fn pure_sync(): int { return 1 + 2 }
let [a, _, ..._] = [1, 2, 3]
let { k, ..._ } = { k: 1, m: 2 }
print(a, k)
";
    let parsed = parse(src, "d.prpl");
    let checked = check_program(&parsed.program, "d.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let wrap = pir.functions.iter().find(|f| f.name == "wrap").unwrap();
    assert!(wrap.is_decorator && !wrap.is_isolated && wrap.stage_name.is_none());
    let staged = pir.functions.iter().find(|f| f.name == "staged").unwrap();
    assert!(staged.is_isolated && !staged.is_decorator);
    assert_eq!(staged.stage_name.as_deref(), Some("train"));
    assert_eq!(staged.decorators, vec!["wrap".to_owned()]);

    for name in [
        "waits_sleep",
        "waits_http",
        "waits_or",
        "waits_unary",
        "waits_as",
    ] {
        let f = pir.functions.iter().find(|f| f.name == name).unwrap();
        assert_eq!(f.wait_kind, WaitKind::MayWait, "{name}");
    }
    let sync = pir
        .functions
        .iter()
        .find(|f| f.name == "pure_sync")
        .unwrap();
    assert_eq!(sync.wait_kind, WaitKind::Sync);

    assert_pattern_and_negative_verify_edges(&pir);
}

fn assert_pattern_and_negative_verify_edges(pir: &PirModule) {
    assert!(matches!(&pir.main_stmts[0], PirStmt::LetPattern { names, .. } if names == &["a"]));
    assert!(matches!(&pir.main_stmts[1], PirStmt::LetPattern { names, .. } if names == &["k"]));
    assert!(matches!(&pir.main_stmts[2], PirStmt::Print(parts) if parts.len() == 3));

    // Negative pir_verify checks for Print, Slice, OrElse, and unknown record field
    let bad_field = PirExpr::Field {
        base: "x".to_owned(),
        field: "f".to_owned(),
        record_name: "MissingRec".to_owned(),
        ty: Ty::Int,
    };
    assert_defaults_reject_missing_fields(pir, &bad_field);
    let mut bad1 = pir.clone();
    bad1.main_stmts = vec![PirStmt::Print(vec![prpl_pir::PirPrintPart::Expr(
        bad_field.clone(),
        Ty::Int,
    )])];
    assert!(pir_verify(&bad1).is_err());

    let mut bad2 = pir.clone();
    bad2.main_stmts = vec![PirStmt::Expr(PirExpr::Slice {
        line: 1,
        base: Box::new(PirExpr::Int(0)),
        items: vec![prpl_pir::PirIndexItem::Slice {
            start: Some(Box::new(bad_field.clone())),
            end: None,
            step: None,
            inclusive: false,
        }],
        ty: Ty::Unknown,
    })];
    assert!(pir_verify(&bad2).is_err());

    let mut bad3 = pir.clone();
    bad3.main_stmts = vec![PirStmt::Expr(PirExpr::OrElse {
        left: Box::new(PirExpr::Int(0)),
        fallback: Box::new(PirExpr::Int(0)),
        action: prpl_pir::PirOrAction::Return(Some(Box::new(bad_field))),
        ty: Ty::Int,
    })];
    assert!(pir_verify(&bad3).is_err());
}

#[test]
fn ssa_packed_and_unpacked_layouts_and_effect_statements() {
    let src = r"
@pack
type Packed = {
    a: bool
    b: int
}
type Padded = {
    a: bool
    b: int
    c: bool
    d: bool
}
let [x, y] = [1, 2]
for item in [1, 2] {
    print(item)
}
let mut total = x + y
total += 1
print(total)
";
    let parsed = parse(src, "l.prpl");
    let checked = check_program(&parsed.program, "l.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let ssa = lower_to_ssa(&pir);
    assert!(verify_ssa_module(&ssa).is_ok());

    let packed = &ssa.layouts["Packed"];
    assert_eq!(packed.size, 9);
    assert_eq!(packed.align, 1);
    assert_eq!(packed.fields[0], ("a".to_owned(), 0, 1));
    assert_eq!(packed.fields[1], ("b".to_owned(), 1, 8));

    let padded = &ssa.layouts["Padded"];
    assert_eq!(padded.size, 16);
    assert_eq!(padded.align, 8);
    assert_eq!(padded.fields[0], ("b".to_owned(), 0, 8));
    assert_eq!(padded.fields[1], ("a".to_owned(), 8, 1));
    assert_eq!(padded.fields[2], ("c".to_owned(), 9, 1));
    assert_eq!(padded.fields[3], ("d".to_owned(), 10, 1));

    let main_fn = ssa.functions.iter().find(|f| f.name == "__main").unwrap();
    assert!(
        main_fn
            .arena
            .values
            .iter()
            .any(|v| matches!(v.inst, SsaInst::Binary { .. }))
    );
    assert_eq!(
        main_fn
            .arena
            .values
            .iter()
            .filter(|v| matches!(v.inst, SsaInst::Print(_)))
            .count(),
        2
    );
}

#[test]
fn pir_list_generic_and_std_method_ret_ty_killers() {
    let src = r"
use `std/bits`
use `std/text`
use `std/math`
fn inspect(xs: list<int>, s: text): int {
    let a = bits.and(3, 1)
    let b = text.byte_len(s)
    let c = math.sqrt(4.0)
    return a + b
}
";
    let parsed = parse(src, "pir_ty.prpl");
    let checked = check_program(&parsed.program, "pir_ty.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let f = pir.functions.iter().find(|f| f.name == "inspect").unwrap();
    assert_eq!(f.params[0].1, Ty::List(Box::new(Ty::Int)));
    let mut let_tys = std::collections::BTreeMap::new();
    for st in &f.body {
        if let prpl_pir::PirStmt::Let { name, ty, .. } = st {
            let_tys.insert(name.as_str(), ty.clone());
        }
    }
    assert_eq!(let_tys.get("a"), Some(&Ty::Int));
    assert_eq!(let_tys.get("b"), Some(&Ty::Int));
    assert_eq!(let_tys.get("c"), Some(&Ty::Float));
}

#[test]
fn lower_fill_and_preserve_user_defined_accessor_return_type() {
    let source = "fn read(n: int): text { return text(n) }\nlet name = read(3)\nlet xs = fill(2, 1)\nlet root = sqrt(2.0)";
    let parsed = parse(source, "types.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "types.prpl");
    let module = lower_program(&parsed.program, &checked);
    assert!(matches!(
        &module.main_stmts[0],
        PirStmt::Let { ty: Ty::Text, .. }
    ));
    assert!(matches!(&module.main_stmts[1], PirStmt::Let {ty: Ty::List(t), ..} if **t == Ty::Int));
    assert!(matches!(
        &module.main_stmts[2],
        PirStmt::Let { ty: Ty::Float, .. }
    ));
}

#[test]
fn document_lowering_preserves_schema_and_codec_result_types() {
    let source = r"use `std/data`
type Count = int
type Home = { city: text }
type Mail = { email: text }
type Contact = Home | Mail
let doc = data.parse(`[]`, `json`)
let output = data.format(12, `json`)
";
    let parsed = parse(source, "documents.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "documents.prpl"),
    );
    assert_eq!(pir.type_checks["Count"].base, "int");
    assert_eq!(pir.type_checks["Home"].base, "record");
    assert_eq!(pir.type_checks["Home"].fields[0].info.name, "city");
    assert_eq!(pir.type_checks["Contact"].alternatives, ["Home", "Mail"]);
    assert!(matches!(
        &pir.main_stmts[0],
        PirStmt::Let { ty: Ty::Data, .. }
    ));
    assert!(matches!(
        &pir.main_stmts[1],
        PirStmt::Let { ty: Ty::Text, .. }
    ));
}

fn assert_defaults_reject_missing_fields(pir: &PirModule, bad_field: &PirExpr) {
    let mut defaults = pir.clone();
    defaults.functions[0].param_defaults = vec![Some(bad_field.clone())];
    assert!(pir_verify(&defaults).unwrap_err().contains("MissingRec"));
    defaults.functions[0]
        .param_defaults
        .clone_from(&pir.functions[0].param_defaults);
    assert!(pir_verify(&defaults).is_ok());
    let mut pattern = pir.clone();
    let PirStmt::LetPattern {
        pattern: prpl_pir::PirPattern::List(items),
        ..
    } = &mut pattern.main_stmts[0]
    else {
        panic!("expected list pattern");
    };
    let prpl_pir::PirListPatItem::Item { default, .. } = &mut items[0] else {
        panic!("expected item");
    };
    *default = Some(bad_field.clone());
    assert!(pir_verify(&pattern).unwrap_err().contains("MissingRec"));
}

#[test]
fn list_length_shortcut_respects_named_and_local_functions() {
    for declaration in [
        "fn len(xs: int[]): int { return 7 }",
        "fn count(xs: int[]): int { return 7 }\nlet len = count",
    ] {
        let source = format!("{declaration}\nlet xs = [1, 2]\nlet result = len(xs)");
        let parsed = parse(&source, "list.prpl");
        assert!(parsed.diags.is_empty());
        let checked = check_program(&parsed.program, "list.prpl");
        let pir = lower_program(&parsed.program, &checked);
        assert!(
            matches!(pir.main_stmts.last(), Some(PirStmt::Let {
            value: PirExpr::Call { callee, .. }, ..
        }) if callee=="len"),
            "{:?}",
            pir.main_stmts
        );
    }
}

#[test]
fn ternary_keeps_the_common_type_and_propagates_either_input_taint() {
    for source in ["true ? env(`A`) : `clean`", "false ? `clean` : env(`B`)"] {
        let src = format!("let n = true ? 1 : 2\nlet value = {source}");
        let parsed = parse(&src, "select.prpl");
        assert!(parsed.diags.is_empty());
        let pir = lower_program(
            &parsed.program,
            &check_program(&parsed.program, "select.prpl"),
        );
        assert!(matches!(
            pir.main_stmts[0],
            PirStmt::Let { ty: Ty::Int, .. }
        ));
        let ssa = lower_to_ssa(&pir);
        verify_ssa_module(&ssa).unwrap();
        let main = ssa.functions.iter().find(|f| f.name == "__main").unwrap();
        let tags: Vec<_> = main
            .arena
            .values
            .iter()
            .filter(|v| matches!(v.inst, SsaInst::Select { .. }))
            .map(|v| v.taint)
            .collect();
        assert_eq!(
            tags,
            [prpl_pir::TaintTag::Clean, prpl_pir::TaintTag::Tainted]
        );
    }
}

#[test]
fn record_visitor_reaches_nested_fields_in_order() {
    use prpl_pir::visit::{Visitor, walk_expr};
    struct Collector(Vec<i64>);
    impl Visitor for Collector {
        type Break = ();
        fn expr(&mut self, e: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Int(i) = e {
                self.0.push(*i);
            }
            walk_expr(self, e)
        }
    }
    let parsed = parse("let value = { a: 2, b: { c: 5 } }", "visit.prpl");
    assert!(parsed.diags.is_empty());
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "visit.prpl"),
    );
    let mut visitor = Collector(vec![]);
    visitor.block(&pir.main_stmts).unwrap();
    assert_eq!(visitor.0, [2, 5]);
}

#[test]
fn decimal_yields_have_a_decimal_list_type() {
    let parsed = parse("let prices = for v in [1, 2] { yield 1.25d }", "price.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "price.prpl"),
    );
    assert!(matches!(&pir.main_stmts[0], PirStmt::Let {ty: Ty::List(t), ..} if **t == Ty::Decimal));
}

#[test]
fn annotated_decimal_binding_lowers_to_decimal_type() {
    let src = "let mut total: decimal = 0.00d\ntotal = total + 1.25d";
    let parsed = parse(src, "dec_ann.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "dec_ann.prpl"),
    );
    assert!(matches!(
        &pir.main_stmts[0],
        PirStmt::Let {
            ty: Ty::Decimal,
            ..
        }
    ));
    assert!(matches!(
        &pir.main_stmts[1],
        PirStmt::Assign {
            ty: Ty::Decimal,
            ..
        }
    ));
}
