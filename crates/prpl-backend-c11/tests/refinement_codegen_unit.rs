//! Fast unit tests for C11 `type_guard.rs` codegen across all schema kinds:
//! optional, list, array, literal, record, indexed record, union, scalar limits,
//! primitives, words, decimals, enums, generic value args, sharding, and fault-guarded assigns.

use prpl_backend_c11::{emit_c11, emit_native_units};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;

fn emit_lines(lines: &[&str]) -> String {
    let src = lines.join("\n");
    let parsed = parse(&src, "tguard_unit.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "tguard_unit.prpl");
    let pir = lower_program(&parsed.program, &checked);
    emit_c11(&pir, None).expect("emit C11")
}

#[test]
fn c11_emits_non_coercing_type_guards_for_all_schema_variants() {
    let c = emit_lines(&[
        "use `std/regex`",
        "enum Color { Red, Blue }",
        "type LowerName = text(3, 20) check(v => regex.is_match(`^[a-z]+$`, v), `lowercase only`)",
        "type Money<cur: text> = { cents: int(0, _), cur: text } check(m => m.cur == cur, `wrong cur`)",
        "type TagRec = { kind: `ok`, count: u8, price: decimal, color: Color, opt?: LowerName, extra?: int = 1, req: int(1, 10) } check(r => r.count > 0, `pos`)",
        "type NameOrInt = LowerName | int",
        "type Mat = LowerName[2]",
        "type OpenRec = { fixed: LowerName, [key: text]: int } check(r => r.fixed != `bad`, `no bad`)",
        "type Wrap<T> = { item: T }",
        "fn use_all<T>(a: LowerName?, b: LowerName[], c: TagRec, d: NameOrInt, e: Mat, f: Money<`EUR`>, g: OpenRec, h: Wrap<LowerName>, raw: text): int {",
        "    let mut plain: int = 0",
        "    plain = 1",
        "    let mut n: LowerName = `good`",
        "    n = raw",
        "    return b.len + plain",
        "}",
    ]);
    let guard_start = c
        .find("(prpl_val_t v, unsigned depth) {")
        .expect("first tguard body");
    let fn_start = c.rfind("prpl_fn_use_all(").expect("use_all body");
    let guards = &c[guard_start..fn_start];
    let fn_body = &c[fn_start..];

    for needle in [
        "prpl_tguard_entry_",
        "PRPL_CODE_F005",
        "PRPL_MSG_RANGE_DEPTH",
        "if (v.tag == PV_NULL) return NULL;",
        "if (v.tag != PV_LIST || !v.as.list) return PRPL_MSG_EXPECTED_LIST;",
        "PRPL_MSG_SHAPE_MISMATCH",
        "if (v.tag != PV_REC || !v.as.rec) return PRPL_MSG_EXPECTED_RECORD;",
        "if (!f6) return PRPL_MSG_MISSING_REQUIRED_FIELD;",
        "if (f4->tag != PV_NULL) {\n            const char *fwhy4 = prpl_tguard_",
        "for (int64_t i = 0; i < v.as.rec->len; ++i) {\n        if (!(",
        "return NULL;\n}\n",
        "PRPL_MSG_EXPECTED_LITERAL",
        "PRPL_MSG_NO_MATCHING_UNION_MEMBER",
        "PRPL_MSG_INVALID_RECORD_FIELD",
        "pv_word_fits(",
        "return v.tag == PV_DECIMAL ? NULL : PRPL_MSG_TYPED_VALUE;",
        "strcmp(v.as.en->enum_name, \"Color\") == 0",
        "prpl_v_cur = pv_text(\"EUR\");",
        "pv_in_range(",
        "lowercase only",
    ] {
        assert!(guards.contains(needle), "missing `{needle}` in guards");
    }
    assert!(!guards.contains("if (!f4) return PRPL_MSG_MISSING_REQUIRED_FIELD;"));
    assert!(!guards.contains("if (!f5) return PRPL_MSG_MISSING_REQUIRED_FIELD;"));
    assert!(fn_body.contains("prpl_v_plain = "));
    assert!(!fn_body.contains("if (!g_prpl_in_fault) prpl_v_plain ="));
    assert!(fn_body.contains("if (!g_prpl_in_fault) prpl_v_n ="));
}

#[test]
fn c11_skips_predicate_for_uninstantiated_value_param_and_tracks_sharded_tguards() {
    let c = emit_lines(&[
        "type Money<cur: text> = { cents: int(0, _), cur: text } check(m => m.cur == cur, `wrong cur`)",
        "fn add<c: text>(a: Money<c>, b: Money<c>): Money<c> { return { cents: a.cents + b.cents, cur: a.cur } }",
    ]);
    let guard_start = c
        .find("(prpl_val_t v, unsigned depth) {")
        .expect("first tguard body");
    let fn_start = c.rfind("prpl_fn_add(").expect("add body");
    let guards = &c[guard_start..fn_start];
    assert!(!guards.contains("prpl_v_cur"));

    let mut lines = vec![
        "type Even = int check(v => v % 2 == 0, `even`)".to_owned(),
        "fn checked_fn(x: Even): int { return x }".to_owned(),
    ];
    for i in 0..18 {
        lines.push(format!("fn helper_{i}(x: int): int {{ return x + {i} }}"));
    }
    let src = lines.join("\n");
    let parsed = parse(&src, "sharded_tguard.prpl");
    let checked = check_program(&parsed.program, "sharded_tguard.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let units = emit_native_units(&pir).expect("emit sharded units");
    assert!(units.entry.contains("prpl_fn_checked_fn"));
    assert!(!units.functions.iter().any(|(name, _)| name == "checked_fn"));
}
