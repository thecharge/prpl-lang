//! Comprehensive tests for `prpl-pir` (Tasks 6.1–6.4):
//! arena SSA IR, `pir_verify`, `insta` snapshot, language conformance lowering,
//! zero-extra-allocation streaming `as` validator, mutant schemata, and `OTel` pass spans.

use prpl_check::{WaitKind, check_program};
use prpl_pir::{
    BlockId, PassTracer, PirExpr, PirIsTarget, PirOrAction, PirStmt, RegionId, SsaInst,
    SsaTerminator, StreamFormat, TaintTag, ValueId, count_required_fields,
    instrument_mutant_schemata, lower_program, lower_stream_validator, lower_to_ssa,
    mutant_binop_pair, pir_verify, render_ssa_module, validate_csv_streaming_zero_alloc,
    verify_ssa_module,
};
use prpl_syntax::ast::BinOp;
use prpl_syntax::parse;
use std::fs;
use std::path::PathBuf;

#[test]
fn ssa_lowering_verifier_layouts_and_inline_snapshot() {
    let src = r"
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
    defer print(`done`)
    let mut acc = 0
    for i in 0..x {
        if i > 2 {
            acc += i
        }
    }
    return acc
}

print(compute(5))
";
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
    insta::assert_snapshot!(rendered.lines().take(13).collect::<Vec<_>>().join("\n"), @r#"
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
        v7: Int [Clean] = LoadVar("x")
        v8: Int [Clean] = StoreVar { name: "i", val: ValueId(6) }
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
fn lowering_covers_level2_and_level3_constructs_and_all_language_examples() {
    let src = r"
@allow_unsafe(`ffi`)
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
        let _ = env(`HOME`)
    })
}
";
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

    // Verify pir_verify passes on every language example and conformance case!
    let fixture_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/language");
    let mut verified_count = 0usize;
    for dir in [
        fixture_root.join("examples"),
        fixture_root.join("conformance/cases"),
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
        "expected >=50 verified language fixtures, got {verified_count}"
    );
}

#[test]
fn streaming_validator_zero_extra_allocations_and_field_paths() {
    let src = r"
type Person = {
    name: text(1, 20)
    age: int(0, 150)
    city: text = `unknown`
}
";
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
}

#[test]
fn mutant_schemata_rich_traversal_and_operator_pairs() {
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
    let pairs = [
        (BinOp::Sub, Some(("-", "+"))),
        (BinOp::Mul, Some(("*", "/"))),
        (BinOp::Ne, Some(("!=", "=="))),
        (BinOp::Lt, Some(("<", "<="))),
        (BinOp::Le, Some(("<=", "<"))),
        (BinOp::Gt, Some((">", ">="))),
        (BinOp::Ge, Some((">=", ">"))),
        (BinOp::And, None),
    ];
    for (op, expected) in pairs {
        assert_eq!(mutant_binop_pair(op), expected);
    }
}

#[test]
fn task_6_2_exhaustive_level1_to_3_pir_and_ssa_lowering() {
    let src = r"
use `std/math`
use `std/json`
use `std/http`

enum Choice {
    None
    Some(int)
}

type Boxed = {
    x: int
}

fn add(a: int, b: int): int {
    return a + b
}

fn overload_fn(x: int): int { return x }
fn overload_fn(x: text): text { return x }

fn handle_all(c: Choice, xs: int[]): int {
    if c is Choice.Some(v) {
        let msg = `got {v}`
        let _ = msg
    } else if c is null {
        return 0
    }
    let dbl = (n: int) => n * 2
    let piped = 3 |> add(4)
    let [first, ...rest] = xs
    let mut ys = [1, 2, 3]
    ys[0] = first
    let sl = ys[0:2]
    let rec = { x: piped }
    let root = math.sqrt(9.0)
    let raw = http.get(`https://example.invalid`) or return 0
    let parsed = json.parse(raw) as Boxed or exit `bad json`
    for item in ys cap auto {
        yield item
    }
    let _ = dbl
    let _ = rest
    let _ = sl
    let _ = rec
    let _ = root
    let _ = parsed
    return 1
}

prove `nonneg` {
    assert(1 + 1 == 2)
}
";
    let parsed = parse(src, "task62.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "task62.prpl");
    let pir = lower_program(&parsed.program, &checked);
    pir_verify(&pir).expect("pir_verify must succeed on all L1-L3 constructs");

    assert_eq!(pir.imports.len(), 3);
    assert!(pir.enums.contains_key("Choice"));
    assert_eq!(pir.proves.len(), 1);
    assert_eq!(pir.proves[0].name, "nonneg");
    // Overloaded functions get distinct SSA names
    assert!(pir.functions.iter().any(|f| f.name == "overload_fn"));
    assert!(
        pir.functions
            .iter()
            .any(|f| f.name == "overload_fn$overload1")
    );

    let handle_fn = pir
        .functions
        .iter()
        .find(|f| f.name == "handle_all")
        .expect("handle_all lowered");
    assert_eq!(handle_fn.wait_kind, WaitKind::MayWait);
    assert_task_6_2_pir_body(&handle_fn.body);
    assert_task_6_2_ssa_body(&pir);
}

fn assert_task_6_2_pir_body(body: &[PirStmt]) {
    assert!(matches!(
        &body[0],
        PirStmt::If {
            cond: PirExpr::Is {
                target: PirIsTarget::Named { path, bindings },
                ..
            },
            ..
        } if path == &["Choice", "Some"] && bindings == &["v"]
    ));
    assert!(body.iter().any(|s| matches!(
        s,
        PirStmt::Let {
            name,
            value: PirExpr::Lambda { .. },
            ..
        } if name == "dbl"
    )));
    assert!(body.iter().any(|s| matches!(
        s,
        PirStmt::Let {
            name,
            value: PirExpr::Call { callee, args, .. },
            ..
        } if name == "piped" && callee == "add" && args.len() == 2
    )));
    assert!(body.iter().any(|s| matches!(
        s,
        PirStmt::LetPattern { names, .. } if names == &["first", "rest"]
    )));
    assert!(
        body.iter()
            .any(|s| matches!(s, PirStmt::AssignTarget { .. }))
    );
    assert!(body.iter().any(|s| matches!(
        s,
        PirStmt::Let {
            name,
            value: PirExpr::Slice { .. },
            ..
        } if name == "sl"
    )));
    assert!(body.iter().any(|s| matches!(
        s,
        PirStmt::Let {
            name,
            value: PirExpr::RecordLit { .. },
            ..
        } if name == "rec"
    )));
    assert!(body.iter().any(|s| matches!(
        s,
        PirStmt::Let {
            name,
            value: PirExpr::MethodCall { method, .. },
            ..
        } if name == "root" && method == "sqrt"
    )));
    assert!(body.iter().any(|s| matches!(
        s,
        PirStmt::Let {
            name,
            value: PirExpr::OrElse { action: PirOrAction::Return(Some(_)), .. },
            ..
        } if name == "raw"
    )));
    assert!(body.iter().any(|s| matches!(
        s,
        PirStmt::Let {
            name,
            value: PirExpr::OrElse { action: PirOrAction::Exit(Some(_)), .. },
            ..
        } if name == "parsed"
    )));
    assert!(
        body.iter()
            .any(|s| matches!(s, PirStmt::ForEach { cap: Some(0), .. }))
    );
}

fn assert_task_6_2_ssa_body(pir: &prpl_pir::PirModule) {
    let ssa = lower_to_ssa(pir);
    verify_ssa_module(&ssa).expect("SSA module must verify");
    let ssa_fn = ssa
        .functions
        .iter()
        .find(|f| f.name == "handle_all")
        .unwrap();
    let insts = &ssa_fn.arena.values;
    assert!(
        insts
            .iter()
            .any(|v| matches!(v.inst, SsaInst::TypeIs { .. }))
    );
    assert!(
        insts
            .iter()
            .any(|v| matches!(v.inst, SsaInst::FormatStr(_)))
    );
    assert!(
        insts
            .iter()
            .any(|v| matches!(v.inst, SsaInst::MakeClosure { .. }))
    );
    assert!(insts.iter().any(|v| matches!(v.inst, SsaInst::MakeList(_))));
    assert!(
        insts
            .iter()
            .any(|v| matches!(v.inst, SsaInst::MakeRecord(_)))
    );
    assert!(
        insts
            .iter()
            .any(|v| matches!(v.inst, SsaInst::Slice { .. }))
    );
    assert!(
        insts
            .iter()
            .any(|v| matches!(v.inst, SsaInst::StoreTarget { .. }))
    );
    assert!(
        insts
            .iter()
            .any(|v| matches!(v.inst, SsaInst::ValidateAs { .. }))
    );
    assert!(
        insts
            .iter()
            .any(|v| matches!(v.inst, SsaInst::OrUnwrap { .. }))
    );
    assert!(insts.iter().any(
        |v| matches!(v.inst, SsaInst::MethodCall { ref method, .. } if method == "get")
            && v.taint == TaintTag::Tainted
    ));
}

#[test]
fn task_6_2_pir_verify_passes_100_percent_conformance_examples_and_both_books() {
    fn collect_prpl(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    collect_prpl(&p, out);
                } else if p.extension().and_then(|s| s.to_str()) == Some("prpl") {
                    out.push(p);
                }
            }
        }
    }

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let fixture_root = repo_root.join("tests/language");
    let mut files = Vec::new();
    collect_prpl(&fixture_root.join("conformance/cases"), &mut files);
    collect_prpl(&fixture_root.join("examples"), &mut files);
    collect_prpl(&fixture_root.join("book"), &mut files);
    collect_prpl(&repo_root.join("docs"), &mut files);
    files.sort();

    let mut parseable_total = 0usize;
    let mut verified_total = 0usize;
    for path in &files {
        let text = fs::read_to_string(path).unwrap();
        let parsed = parse(&text, &path.display().to_string());
        if parsed.diags.is_empty() {
            parseable_total += 1;
            let checked = check_program(&parsed.program, &path.display().to_string());
            let pir = lower_program(&parsed.program, &checked);
            pir_verify(&pir)
                .unwrap_or_else(|e| panic!("pir_verify failed for {}: {e}", path.display()));
            verified_total += 1;
        }
    }
    assert_eq!(verified_total, parseable_total);
    assert!(
        verified_total >= 140,
        "expected >=140 verified conformance/example/book files, got {verified_total}"
    );
}

#[test]
fn streaming_csv_validates_required_fields_beyond_the_stack_index() {
    use prpl_pir::{FieldCheckOp, StreamValidatorPlan};
    let fields = (0..33).map(|i| format!("port_{i}")).collect::<Vec<_>>();
    let plan = StreamValidatorPlan {
        record_name: "Ports".into(),
        format: StreamFormat::Csv,
        ops: fields
            .iter()
            .map(|name| FieldCheckOp {
                name: name.clone(),
                ty: "int".into(),
                min_bound: Some(1),
                max_bound: Some(65535),
                has_default: false,
            })
            .collect(),
    };
    let header = fields.join(",");
    let prefix = ["1"; 32].join(",");
    for value in ["65535", "1"] {
        let csv = format!("{header}\n{prefix},{value}\n");
        let stats = validate_csv_streaming_zero_alloc(&plan, &csv).unwrap();
        assert_eq!((stats.rows_validated, stats.extra_allocations), (1, 0));
    }
    for (suffix, message) in [
        ("", "missing required field"),
        (",", "missing required field"),
        (",65536", "above upper limit"),
    ] {
        let csv = format!("{header}\n{prefix}{suffix}\n");
        let error = validate_csv_streaming_zero_alloc(&plan, &csv).unwrap_err();
        assert_eq!(error.field_path, "[0].port_32");
        assert_eq!(error.message, message);
    }
}
