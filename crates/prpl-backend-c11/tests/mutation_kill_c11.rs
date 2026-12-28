#![forbid(unsafe_code)]
//! Fast deterministic codegen tests targeting surviving mutants in `emit_val`.

use prpl_backend_c11::{emit_c11, emit_val::needs_value_emitter};
use prpl_check::{Ty, check_program};
use prpl_pir::{PirExpr, PirModule, PirStmt, lower_program};
use prpl_syntax::{
    ast::{AssignOp, TypeExpr},
    parse,
    range_guard::Guard,
    record_contract::RecordContract,
};
use std::{collections::BTreeMap, sync::Arc};

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "m.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    lower_program(&parsed.program, &check_program(&parsed.program, "m.prpl"))
}

fn emit(src: &str) -> String {
    emit_c11(&lower(src), None).expect("emit_c11")
}

fn fn_slice<'a>(c: &'a str, marker: &str) -> &'a str {
    let mut offset = 0;
    while let Some(pos) = c[offset..].find(marker) {
        let start = offset + pos;
        let line_end = c[start..].find('\n').map_or(c.len(), |n| start + n);
        if c[start..line_end].ends_with('{') {
            let rest = &c[start..];
            let end = rest
                .find("\n}\n")
                .unwrap_or_else(|| panic!("missing `{marker}`"));
            return &rest[..end + 3];
        }
        offset = line_end;
    }
    panic!("missing `{marker}`");
}

fn u8_guard() -> Guard {
    Guard::compile(
        &TypeExpr::Named {
            path: vec!["u8".to_owned()],
            args: Vec::new(),
        },
        |_| None,
    )
    .expect("u8 guard")
}

// Group A: helpers.rs — fn_can_rewind_scratch & returns_are_pure_scalar

#[test]
fn scratch_rewind_enabled_for_pure_scalar_fn_and_callee() {
    let c = emit(
        "enum Tag { A }\n\
         fn helper(n: int, tag: text): int {\n\
             let tmp = { k: tag }\n\
             let mut k = n\n\
             k = k + 1\n\
             return k\n\
         }\n\
         fn entry(x: int, tag: text): int {\n\
             let s = { k: tag }\n\
             return helper(x, tag)\n\
         }\n\
         print(entry(3, `ok`))",
    );
    let helper = fn_slice(&c, "static prpl_val_t prpl_fn_helper(");
    assert!(helper.contains("prpl_arena_mark_t _fmark"), "{helper}");
    assert!(helper.contains("prpl_arena_rewind(_fmark"), "{helper}");
    let entry = fn_slice(&c, "static prpl_val_t prpl_fn_entry(");
    assert!(entry.contains("prpl_arena_mark_t _fmark"), "{entry}");
    assert!(entry.contains("prpl_arena_rewind(_fmark"), "{entry}");
}

#[test]
fn scratch_rewind_disabled_by_signature_and_modifiers() {
    let mut m = lower(
        "enum Tag { A }\n\
         @decorator\n\
         fn wrap(f: fn(int): int): fn(int): int { return f }\n\
         fn ret_text(): text { return `hi` }\n\
         fn with_mut(mut x: int): int {\n\
             x = x + 1\n\
             return x\n\
         }\n\
         fn with_data(x: int, d: text): int {\n\
             let _ = { k: d }\n\
             return x\n\
         }\n\
         @wrap\n\
         fn dec_fn(x: int): int { return x }\n\
         @stage(`s1`)\n\
         fn st_fn(x: int): int { return x }\n\
         print(ret_text())",
    );
    let wd = m
        .functions
        .iter_mut()
        .find(|f| f.name == "with_data")
        .unwrap();
    wd.params[1].1 = Ty::Data;
    let c = emit_c11(&m, None).expect("emit_c11");
    for marker in [
        "static prpl_val_t prpl_fn_ret_text(",
        "static prpl_val_t prpl_fn_with_mut(",
        "static prpl_val_t prpl_fn_with_data(",
        "static prpl_val_t prpl_fn_raw_dec_fn(",
        "static prpl_val_t prpl_fn_raw_st_fn(",
    ] {
        let body = fn_slice(&c, marker);
        assert!(
            !body.contains("prpl_arena_mark_t _fmark"),
            "{marker}:\n{body}"
        );
    }
}

#[test]
fn scratch_rewind_disabled_when_module_captures_binding() {
    let c = emit(
        "let g = 10\n\
         fn read_g(): int { return g }\n\
         fn pure_f(x: int): int { return x + 1 }\n\
         print(read_g() + pure_f(2))",
    );
    let body = fn_slice(&c, "static prpl_val_t prpl_fn_pure_f(");
    assert!(!body.contains("prpl_arena_mark_t _fmark"), "{body}");
}

#[test]
fn scratch_rewind_disabled_when_return_not_pure_scalar() {
    let mut module = lower(
        "enum Tag { A }\n\
         fn nested_ret(flag: bool): int {\n\
             if flag { return 1 }\n\
             return 2\n\
         }\n\
         print(nested_ret(true))",
    );
    let f = module
        .functions
        .iter_mut()
        .find(|f| f.name == "nested_ret")
        .unwrap();
    if let PirStmt::If { then_body, .. } = &mut f.body[0] {
        then_body[0] = PirStmt::Return(Some(PirExpr::Text("heap".to_owned())));
    }
    let c = emit_c11(&module, None).expect("emit_c11");
    let body = fn_slice(&c, "static prpl_val_t prpl_fn_nested_ret(");
    assert!(!body.contains("prpl_arena_mark_t _fmark"), "{body}");
}

#[test]
fn scratch_rewind_disabled_by_body_or_callee_effects() {
    let c = emit(
        "use `std/queue`\n\
         fn mutates_idx(xs: list<int>): int {\n\
             let mut a = xs\n\
             a[0] = 1\n\
             return 0\n\
         }\n\
         fn has_defer(x: int): int {\n\
             defer print(x)\n\
             return x\n\
         }\n\
         fn calls_mut(xs: list<int>): int {\n\
             let _ = mutates_idx(xs)\n\
             return 1\n\
         }\n\
         fn calls_defer(x: int): int {\n\
             let _ = has_defer(x)\n\
             return 1\n\
         }\n\
         fn uses_queue(r: Ring<int>): int {\n\
             queue.push(r, 1)\n\
             return 1\n\
         }\n\
         print(calls_mut([1]) + calls_defer(2))",
    );
    for marker in [
        "static prpl_val_t prpl_fn_mutates_idx(",
        "static prpl_val_t prpl_fn_has_defer(",
        "static prpl_val_t prpl_fn_calls_mut(",
        "static prpl_val_t prpl_fn_calls_defer(",
        "static prpl_val_t prpl_fn_uses_queue(",
    ] {
        let body = fn_slice(&c, marker);
        assert!(
            !body.contains("prpl_arena_mark_t _fmark"),
            "{marker}:\n{body}"
        );
    }
}

// Group B: helpers.rs — expr_is_pure_scalar, OuterMutation, check_rewind

#[test]
fn loop_rewind_distinguishes_pure_and_impure_ternary_assignments() {
    let mk_loop_mod = |rhs: PirExpr| {
        let mut m = lower(
            "enum Tag { A }\n\
             fn run(tag: text): int {\n\
                 let _ = { k: tag }\n\
                 let mut x = 0\n\
                 for i in 0..3 { x = i }\n\
                 return x\n\
             }\n\
             print(run(`ok`))",
        );
        let f = m.functions.iter_mut().find(|f| f.name == "run").unwrap();
        if let PirStmt::ForRange { body, .. } = &mut f.body[2]
            && let PirStmt::Assign { value, .. } = &mut body[0]
        {
            *value = rhs;
        }
        emit_c11(&m, None).expect("emit_c11")
    };
    let pure = PirExpr::Ternary {
        cond: Box::new(PirExpr::Bool(true)),
        then_expr: Box::new(PirExpr::Int(1)),
        else_expr: Box::new(PirExpr::Int(2)),
        ty: Ty::Int,
    };
    let c_pure = mk_loop_mod(pure);
    let f_pure = fn_slice(&c_pure, "static prpl_val_t prpl_fn_run(");
    assert!(f_pure.contains("prpl_arena_mark_t _lmark"), "{f_pure}");
    assert!(!f_pure.contains("prpl_val_carry"), "{f_pure}");

    for impure in [
        PirExpr::Ternary {
            cond: Box::new(PirExpr::Bool(true)),
            then_expr: Box::new(PirExpr::Text("a".to_owned())),
            else_expr: Box::new(PirExpr::Int(2)),
            ty: Ty::Int,
        },
        PirExpr::Ternary {
            cond: Box::new(PirExpr::Bool(true)),
            then_expr: Box::new(PirExpr::Int(1)),
            else_expr: Box::new(PirExpr::Text("b".to_owned())),
            ty: Ty::Int,
        },
        PirExpr::Ternary {
            cond: Box::new(PirExpr::Bool(true)),
            then_expr: Box::new(PirExpr::Int(1)),
            else_expr: Box::new(PirExpr::Int(2)),
            ty: Ty::Unknown,
        },
    ] {
        let c_imp = mk_loop_mod(impure);
        let f_imp = fn_slice(&c_imp, "static prpl_val_t prpl_fn_run(");
        assert!(f_imp.contains("prpl_val_carry"), "{f_imp}");
    }
}

#[test]
fn loop_locals_and_callee_locals_are_tracked_separately() {
    let c = emit(
        "enum Tag { A }\n\
         fn callee_ok(): int {\n\
             let mut loc = `a`\n\
             loc = `b`\n\
             let [p, q] = [`x`, `y`]\n\
             p = `z`\n\
             return 1\n\
         }\n\
         fn run(): int {\n\
             let mut acc = 0\n\
             for i in 0..3 {\n\
                 let mut inner = [1]\n\
                 inner = [2]\n\
                 let [a, b] = [`u`, `v`]\n\
                 a = `w`\n\
                 acc = acc + callee_ok()\n\
             }\n\
             return acc\n\
         }\n\
         print(run())",
    );
    let body = fn_slice(&c, "static prpl_val_t prpl_fn_run(");
    assert!(body.contains("prpl_arena_mark_t _lmark"), "{body}");
    assert!(!body.contains("prpl_val_carry"), "{body}");
    assert!(!body.contains("prpl_text_carry"), "{body}");
}

#[test]
fn loop_assignment_rhs_side_effects_block_rewind() {
    let mut m = lower(
        "extern fn ext_text(): text\n\
         fn run(): text {\n\
             let mut out = ``\n\
             for i in 0..3 {\n\
                 let mut loc = ``\n\
                 loc = ext_text()\n\
             }\n\
             return out\n\
         }\n\
         print(run())",
    );
    let c1 = emit_c11(&m, None).expect("emit_c11");
    let b1 = fn_slice(&c1, "static prpl_val_t prpl_fn_run(");
    assert!(!b1.contains("prpl_arena_mark_t _lmark"), "{b1}");
    assert!(!b1.contains("prpl_scope _lscope"), "{b1}");

    let f = m.functions.iter_mut().find(|f| f.name == "run").unwrap();
    if let PirStmt::ForRange { body, .. } = &mut f.body[1] {
        body.remove(0);
        if let PirStmt::Assign { name, .. } = &mut body[0] {
            *name = "out".to_owned();
        }
    }
    let c2 = emit_c11(&m, None).expect("emit_c11");
    let b2 = fn_slice(&c2, "static prpl_val_t prpl_fn_run(");
    assert!(!b2.contains("prpl_arena_mark_t _lmark"), "{b2}");
    assert!(!b2.contains("prpl_text_carry"), "{b2}");
}

#[test]
fn loop_outer_self_push_uses_scope_and_rejects_impure_item() {
    let c_ok = emit(
        "fn run(): list<int> {\n\
             let mut xs: list<int> = []\n\
             for i in 0..3 {\n\
                 xs = xs.push(i)\n\
             }\n\
             return xs\n\
         }\n\
         print(run())",
    );
    let b_ok = fn_slice(&c_ok, "static prpl_val_t prpl_fn_run(");
    assert!(b_ok.contains("prpl_scope _lscope"), "{b_ok}");
    assert!(!b_ok.contains("prpl_val_carry"), "{b_ok}");

    let c_bad = emit(
        "extern fn ext_int(): int\n\
         fn run(): list<int> {\n\
             let mut xs: list<int> = []\n\
             for i in 0..3 {\n\
                 xs = xs.push(ext_int())\n\
             }\n\
             return xs\n\
         }\n\
         print(run())",
    );
    let b_bad = fn_slice(&c_bad, "static prpl_val_t prpl_fn_run(");
    assert!(!b_bad.contains("prpl_scope _lscope"), "{b_bad}");
    assert!(!b_bad.contains("prpl_arena_mark_t _lmark"), "{b_bad}");
}

#[test]
fn loop_return_defer_and_assign_target_rewind_rules() {
    let c = emit(
        "use `std/queue`\n\
         extern fn ext_int(): int\n\
         fn ret_in_loop(tag: text): int {\n\
             let _ = { k: tag }\n\
             for i in 0..3 { if i == 2 { return i } }\n\
             return 0\n\
         }\n\
         fn ret_with_carry(): text {\n\
             let mut s = ``\n\
             for i in 0..3 {\n\
                 s = `x`\n\
                 if i == 2 { return s }\n\
             }\n\
             return s\n\
         }\n\
         fn ret_with_impure(tag: text): int {\n\
             let _ = { k: tag }\n\
             for i in 0..3 { return ext_int() }\n\
             return 0\n\
         }\n\
         fn defer_with_impure(tag: text): int {\n\
             let _ = { k: tag }\n\
             for i in 0..3 { defer ext_int() }\n\
             return 0\n\
         }\n\
         fn assign_target_in_loop(): list<int> {\n\
             let mut a = [1, 2, 3]\n\
             for i in 0..3 { a[0] = i }\n\
             return a\n\
         }\n\
         fn queue_callee(r: Ring<int>): int {\n\
             queue.push(r, 1)\n\
             return 1\n\
         }\n\
         fn loop_calls_queue(r: Ring<int>): int {\n\
             for i in 0..3 { let _ = queue_callee(r) }\n\
             return 0\n\
         }\n\
         print(ret_in_loop(`ok`))",
    );
    let b_ret = fn_slice(&c, "static prpl_val_t prpl_fn_ret_in_loop(");
    assert!(b_ret.contains("prpl_scope _lscope"), "{b_ret}");

    for marker in [
        "static prpl_val_t prpl_fn_ret_with_carry(",
        "static prpl_val_t prpl_fn_ret_with_impure(",
        "static prpl_val_t prpl_fn_defer_with_impure(",
        "static prpl_val_t prpl_fn_assign_target_in_loop(",
    ] {
        let body = fn_slice(&c, marker);
        assert!(!body.contains("prpl_scope _lscope"), "{marker}:\n{body}");
        assert!(
            !body.contains("prpl_arena_mark_t _lmark"),
            "{marker}:\n{body}"
        );
    }
    let b_q = fn_slice(&c, "static prpl_val_t prpl_fn_loop_calls_queue(");
    assert!(b_q.contains("prpl_scope _lscope"), "{b_q}");
}

#[test]
fn callee_assigning_outer_binding_blocks_loop_rewind() {
    let mut m = lower(
        "enum Tag { A }\n\
         fn bad_callee(): int {\n\
             let mut x = `a`\n\
             x = `b`\n\
             return 1\n\
         }\n\
         fn run(): int {\n\
             for i in 0..3 {\n\
                 let mut x = `loop`\n\
                 let _ = bad_callee()\n\
             }\n\
             return 0\n\
         }\n\
         print(run())",
    );
    let f = m
        .functions
        .iter_mut()
        .find(|f| f.name == "bad_callee")
        .unwrap();
    f.body.remove(0);
    let c = emit_c11(&m, None).expect("emit_c11");
    let body = fn_slice(&c, "static prpl_val_t prpl_fn_run(");
    assert!(!body.contains("prpl_arena_mark_t _lmark"), "{body}");
    assert!(!body.contains("prpl_scope _lscope"), "{body}");
}

// Group C: arguments.rs — needs_member_names, WritesVar, emit_first

#[test]
fn needs_member_names_triggers_when_any_field_is_c_keyword() {
    let m = lower("type Mixed = { ok: int, int: int }\nlet x = 1");
    assert!(needs_value_emitter(&m, None));
}

#[test]
fn emit_first_snapshots_only_when_following_operand_writes_target_var() {
    let c = emit(
        "fn bump(mut a: int): int {\n\
             let _ = { k: a }\n\
             a = a + 1\n\
             return a\n\
         }\n\
         fn read_first(a: int, mut b: int): int {\n\
             let _ = { k: a }\n\
             b = b + 1\n\
             return a + b\n\
         }\n\
         fn f_mut_same(mut x: int): int {\n\
             let _ = { k: 1 }\n\
             return x + bump(x)\n\
         }\n\
         fn f_mut_other(mut x: int, mut y: int): int {\n\
             let _ = { k: 1 }\n\
             return x + bump(y)\n\
         }\n\
         fn f_mut_readonly_first(x: int, mut y: int): int {\n\
             let _ = { k: 1 }\n\
             return x + read_first(x, y)\n\
         }\n\
         fn f_nested_mut(mut x: int): int {\n\
             let _ = { k: 1 }\n\
             return x + (1 + bump(x))\n\
         }\n\
         fn f_indirect(x: int, cbs: list<fn(): int>): int {\n\
             let _ = { k: 1 }\n\
             return x + cbs[0]()\n\
         }\n\
         print(f_mut_same(1))",
    );
    let s_same = fn_slice(&c, "static prpl_val_t prpl_fn_f_mut_same(");
    assert!(s_same.contains("= pv_share((*prpl_p_x));"), "{s_same}");
    let s_other = fn_slice(&c, "static prpl_val_t prpl_fn_f_mut_other(");
    assert!(s_other.contains("= (*prpl_p_x);"), "{s_other}");
    assert!(!s_other.contains("= pv_share((*prpl_p_x));"), "{s_other}");
    let s_ro = fn_slice(&c, "static prpl_val_t prpl_fn_f_mut_readonly_first(");
    assert!(s_ro.contains("= prpl_v_x;"), "{s_ro}");
    let s_nest = fn_slice(&c, "static prpl_val_t prpl_fn_f_nested_mut(");
    assert!(s_nest.contains("= pv_share((*prpl_p_x));"), "{s_nest}");
    let s_ind = fn_slice(&c, "static prpl_val_t prpl_fn_f_indirect(");
    assert!(s_ind.contains("= pv_share(prpl_v_x);"), "{s_ind}");
}

#[test]
fn writes_var_handles_for_expr_assign_and_assign_target_and_multi_args() {
    let c = emit(
        "fn bump(mut a: list<int>): int {\n\
             a = a.push(1)\n\
             return 1\n\
         }\n\
         fn f_for_assign_same(): int {\n\
             let mut x = 1\n\
             let y = x + (for i in 0..1 {\n\
                 x = 2\n\
                 yield i\n\
             })[0]\n\
             return y\n\
         }\n\
         fn f_for_assign_other(): int {\n\
             let mut x = 1\n\
             let mut z = 1\n\
             let y = x + (for i in 0..1 {\n\
                 z = 2\n\
                 yield i\n\
             })[0]\n\
             return y\n\
         }\n\
         fn f_for_target_same(): list<int> {\n\
             let mut x = [1]\n\
             let _ = x.slice(0, (for i in 0..1 {\n\
                 x[0] = 2\n\
                 yield i\n\
             })[0])\n\
             return x\n\
         }\n\
         fn f_for_target_other(): list<int> {\n\
             let mut x = [1]\n\
             let mut z = [1]\n\
             let _ = x.slice(0, (for i in 0..1 {\n\
                 z[0] = 2\n\
                 yield i\n\
             })[0])\n\
             return x\n\
         }\n\
         fn f_multi_arg_var(mut x: list<int>): list<int> {\n\
             return x.slice(0, bump(x))\n\
         }\n\
         fn f_multi_arg_expr(mut y: list<int>): list<int> {\n\
             return [1, 2].slice(0, bump(y))\n\
         }\n\
         print(f_for_assign_same())",
    );
    assert!(
        fn_slice(&c, "static prpl_val_t prpl_fn_f_for_assign_same(").contains("pv_share(prpl_v_x)")
    );
    assert!(
        !fn_slice(&c, "static prpl_val_t prpl_fn_f_for_assign_other(")
            .contains("pv_share(prpl_v_x)")
    );
    assert!(
        fn_slice(&c, "static prpl_val_t prpl_fn_f_for_target_same(").contains("pv_share(prpl_v_x)")
    );
    assert!(
        !fn_slice(&c, "static prpl_val_t prpl_fn_f_for_target_other(")
            .contains("pv_share(prpl_v_x)")
    );
    assert!(
        fn_slice(&c, "static prpl_val_t prpl_fn_f_multi_arg_var(")
            .contains("pv_share((*prpl_p_x))")
    );
    assert!(fn_slice(&c, "static prpl_val_t prpl_fn_f_multi_arg_expr(").contains("pv_share("));
}

#[test]
fn writes_var_resolves_index_field_and_unknown_root_in_mut_call() {
    let mk_call_arg = |arg: PirExpr| {
        let mut m = lower(
            "type Row = { f: int }\n\
             fn bump(mut a: int): int {\n\
                 a = a + 1\n\
                 return a\n\
             }\n\
             fn run(mut x: int, mut y: int): int { return x + bump(y) }\n\
             print(run(1, 2))",
        );
        let f = m.functions.iter_mut().find(|f| f.name == "run").unwrap();
        if let PirStmt::Return(Some(PirExpr::Binary { right, .. })) = &mut f.body[0]
            && let PirExpr::Call { args, .. } = right.as_mut()
        {
            args[0] = arg;
        }
        let c = emit_c11(&m, None).expect("emit_c11");
        fn_slice(&c, "static prpl_val_t prpl_fn_run(").to_owned()
    };
    let idx_x = PirExpr::Index {
        base: Box::new(PirExpr::Var("x".to_owned(), Ty::List(Box::new(Ty::Int)))),
        index: Box::new(PirExpr::Int(0)),
        ty: Ty::Int,
        line: 1,
    };
    let idx_y = PirExpr::Index {
        base: Box::new(PirExpr::Var("y".to_owned(), Ty::List(Box::new(Ty::Int)))),
        index: Box::new(PirExpr::Int(0)),
        ty: Ty::Int,
        line: 1,
    };
    let field_x = PirExpr::Field {
        base: "x".to_owned(),
        record_name: "Row".to_owned(),
        field: "f".to_owned(),
        ty: Ty::Int,
    };
    let field_y = PirExpr::Field {
        base: "y".to_owned(),
        record_name: "Row".to_owned(),
        field: "f".to_owned(),
        ty: Ty::Int,
    };
    assert!(mk_call_arg(idx_x).contains("pv_share((*prpl_p_x))"));
    assert!(!mk_call_arg(idx_y).contains("pv_share((*prpl_p_x))"));
    assert!(mk_call_arg(field_x).contains("pv_share((*prpl_p_x))"));
    assert!(!mk_call_arg(field_y).contains("pv_share((*prpl_p_x))"));
    assert!(mk_call_arg(PirExpr::Int(7)).contains("pv_share((*prpl_p_x))"));
}

// Group D: stmt/loops.rs — iterator_qualifier, emit_self_push, try_emit_rec_field_push, ForRecordList

#[test]
fn iterator_qualifier_marks_volatile_for_nested_defer() {
    let c = emit(
        "fn run(): int {\n\
             for i in 0..3 {\n\
                 if i == 1 { defer print(i) }\n\
             }\n\
             return 0\n\
         }\n\
         print(run())",
    );
    let body = fn_slice(&c, "static prpl_val_t prpl_fn_run(");
    assert!(body.contains("for (volatile int64_t "), "{body}");
}

#[test]
fn emit_self_push_covers_plain_reclaim_and_in_parent() {
    let c = emit(
        "fn run(): list<data> {\n\
             let mut top: list<data> = []\n\
             top = top.push(1)\n\
             top = top.push({ a: 1 })\n\
             for i in 0..3 { top = top.push(i) }\n\
             for i in 0..3 {\n\
                 let mut inner: list<data> = []\n\
                 inner = inner.push({ a: i })\n\
             }\n\
             return top\n\
         }\n\
         print(run())",
    );
    let body = fn_slice(&c, "static prpl_val_t prpl_fn_run(");
    assert!(
        body.contains("pv_self_push(&(prpl_v_top), pv_int(INT64_C(1)));"),
        "{body}"
    );
    assert!(
        body.contains("pv_self_push_reclaim(&(prpl_v_top),"),
        "{body}"
    );
    assert!(
        body.contains("pv_self_push_in_parent(&(prpl_v_top), prpl_v_i, 1);"),
        "{body}"
    );
    assert!(
        body.contains("pv_self_push_reclaim(&(prpl_v_inner),"),
        "{body}"
    );
}

#[test]
fn emit_self_push_handles_check_contract_outside_and_in_parent() {
    let mut m = lower(
        "fn checked_push(): list<int> {\n\
             let mut xs: list<int> = []\n\
             xs = xs.push(1)\n\
             for i in 0..2 { xs = xs.push(i) }\n\
             return xs\n\
         }\n\
         print(checked_push())",
    );
    let guard = u8_guard();
    let wrap_check = |expr: PirExpr| PirExpr::CheckContract {
        expr: Box::new(expr),
        guard: guard.clone(),
        fallible: false,
        line: 1,
    };
    let f = m
        .functions
        .iter_mut()
        .find(|f| f.name == "checked_push")
        .unwrap();
    if let PirStmt::Assign {
        value: PirExpr::MethodCall { args, .. },
        ..
    } = &mut f.body[1]
    {
        args[0] = wrap_check(args[0].clone());
    }
    if let PirStmt::ForRange { body, .. } = &mut f.body[2]
        && let PirStmt::Assign {
            value: PirExpr::MethodCall { args, .. },
            ..
        } = &mut body[0]
    {
        args[0] = wrap_check(args[0].clone());
    }
    let cc = emit_c11(&m, None).expect("emit_c11");
    let fb = fn_slice(&cc, "static prpl_val_t prpl_fn_checked_push(");
    assert!(
        fb.contains("if (!g_prpl_in_fault) pv_self_push(&(prpl_v_xs),"),
        "{fb}"
    );
    assert!(
        fb.contains("if (!g_prpl_in_fault) pv_self_push_in_parent(&(prpl_v_xs),"),
        "{fb}"
    );
}

fn mk_rec_field_push_stmt() -> PirStmt {
    PirStmt::AssignTarget {
        guard: None,
        contract: None,
        line: 7,
        target: PirExpr::Index {
            base: Box::new(PirExpr::Var("r".to_owned(), Ty::Data)),
            index: Box::new(PirExpr::Text("items".to_owned())),
            ty: Ty::List(Box::new(Ty::Int)),
            line: 7,
        },
        op: AssignOp::Set,
        value: PirExpr::MethodCall {
            receiver: Box::new(PirExpr::Field {
                base: "r".to_owned(),
                record_name: "Row".to_owned(),
                field: "items".to_owned(),
                ty: Ty::List(Box::new(Ty::Int)),
            }),
            method: "push".to_owned(),
            args: vec![PirExpr::Int(1)],
            ret_ty: Ty::List(Box::new(Ty::Int)),
            line: 7,
        },
    }
}

fn emit_rec_field_push_case(mutate: impl FnOnce(&mut PirStmt)) -> String {
    let mut m = lower(
        "type Row = { items: list<int>, other: list<int> }\n\
         fn bump(mut a: data): int { return 1 }\n\
         fn run(mut r: data): data { return r }\n\
         print(run({ items: [] }))",
    );
    let mut stmt = mk_rec_field_push_stmt();
    mutate(&mut stmt);
    let f = m.functions.iter_mut().find(|f| f.name == "run").unwrap();
    f.body.insert(0, stmt);
    let c = emit_c11(&m, None).expect("emit_c11");
    fn_slice(&c, "static prpl_val_t prpl_fn_run(").to_owned()
}

fn assert_no_rec_field_push(label: &str, mutate: impl FnOnce(&mut PirStmt)) {
    let out = emit_rec_field_push_case(mutate);
    assert!(
        !out.contains("pv_rec_field_push("),
        "{label} should not emit pv_rec_field_push:\n{out}"
    );
}

#[test]
fn try_emit_rec_field_push_positive_and_target_guards() {
    let pos = emit_rec_field_push_case(|_| {});
    assert!(
        pos.contains("pv_rec_field_push(&((*prpl_p_r)), \"items\", pv_int(INT64_C(1)), 7);"),
        "{pos}"
    );
    let contract = Arc::new(RecordContract {
        fields: BTreeMap::new(),
        index: Vec::new(),
        required: Vec::new(),
    });
    let plan = u8_guard();
    assert_no_rec_field_push("non_set_op", |s| {
        if let PirStmt::AssignTarget { op, .. } = s {
            *op = AssignOp::Add;
        }
    });
    assert_no_rec_field_push("with_contract", move |s| {
        if let PirStmt::AssignTarget { contract: c, .. } = s {
            *c = Some(contract);
        }
    });
    assert_no_rec_field_push("with_plan", move |s| {
        if let PirStmt::AssignTarget { guard: g, .. } = s {
            *g = Some(plan);
        }
    });
    assert_no_rec_field_push("non_index_target", |s| {
        if let PirStmt::AssignTarget { target, .. } = s {
            *target = PirExpr::Var("r".to_owned(), Ty::Data);
        }
    });
    assert_no_rec_field_push("int_index_target", |s| {
        if let PirStmt::AssignTarget {
            target: PirExpr::Index { index, .. },
            ..
        } = s
        {
            **index = PirExpr::Int(0);
        }
    });
}

#[test]
fn try_emit_rec_field_push_value_and_method_guards() {
    assert_no_rec_field_push("non_method_value", |s| {
        if let PirStmt::AssignTarget { value, .. } = s {
            *value = PirExpr::Int(1);
        }
    });
    assert_no_rec_field_push("two_args", |s| {
        if let PirStmt::AssignTarget {
            value: PirExpr::MethodCall { args, .. },
            ..
        } = s
        {
            args.push(PirExpr::Int(2));
        }
    });
    assert_no_rec_field_push("wrong_method", |s| {
        if let PirStmt::AssignTarget {
            value: PirExpr::MethodCall { method, .. },
            ..
        } = s
        {
            *method = "pop".to_owned();
        }
    });
    assert_no_rec_field_push("other_field", |s| {
        if let PirStmt::AssignTarget {
            value: PirExpr::MethodCall { receiver, .. },
            ..
        } = s
        {
            **receiver = PirExpr::Field {
                base: "r".to_owned(),
                record_name: "Row".to_owned(),
                field: "other".to_owned(),
                ty: Ty::List(Box::new(Ty::Int)),
            };
        }
    });
    assert_no_rec_field_push("spread_arg", |s| {
        if let PirStmt::AssignTarget {
            value: PirExpr::MethodCall { args, .. },
            ..
        } = s
        {
            args[0] = PirExpr::Spread(Box::new(PirExpr::Int(1)));
        }
    });
    assert_no_rec_field_push("may_write_var", |s| {
        if let PirStmt::AssignTarget {
            value: PirExpr::MethodCall { args, .. },
            ..
        } = s
        {
            args[0] = PirExpr::Call {
                callee: "bump".to_owned(),
                args: vec![PirExpr::Var("r".to_owned(), Ty::Data)],
                ret_ty: Ty::Int,
                line: 7,
            };
        }
    });
}

#[test]
fn stmt_collection_update_blocks_spread_argument() {
    let mut m = lower(
        "use `std/map`\n\
         fn run(mut m: data, extra: list<data>): int {\n\
             m = map.set(m, `k`, 1)\n\
             return 0\n\
         }\n\
         print(run(map.new(), []))",
    );
    let f = m.functions.iter_mut().find(|f| f.name == "run").unwrap();
    if let PirStmt::Assign {
        value: PirExpr::MethodCall { args, .. },
        ..
    } = &mut f.body[0]
    {
        args[2] = PirExpr::Spread(Box::new(PirExpr::Var(
            "extra".to_owned(),
            Ty::List(Box::new(Ty::Data)),
        )));
    }
    let c = emit_c11(&m, None).expect("emit_c11");
    let out = fn_slice(&c, "static prpl_val_t prpl_fn_run(");
    assert!(!out.contains("pv_map_update_reclaim("), "{out}");
}

#[test]
fn loop_outer_scalar_compound_assign_does_not_carry() {
    let c = emit(
        "fn run(tag: text): int {\n\
             let _ = { k: tag }\n\
             let mut sum = 0\n\
             for i in 0..4 {\n\
                 sum += i\n\
             }\n\
             return sum\n\
         }\n\
         print(run(`ok`))",
    );
    let out = fn_slice(&c, "static prpl_val_t prpl_fn_run(");
    assert!(out.contains("prpl_arena_mark_t _lmark"), "{out}");
    assert!(!out.contains("prpl_val_carry"), "{out}");
}

#[test]
fn for_record_list_emits_per_iteration_and_final_rewind() {
    let mut m = lower(
        "type Row = { v: int }\n\
         enum Tag { A }\n\
         fn run(xs: list<data>): int {\n\
             let mut n = 0\n\
             return n\n\
         }\n\
         print(run([]))",
    );
    let f = m.functions.iter_mut().find(|f| f.name == "run").unwrap();
    f.body.insert(
        1,
        PirStmt::ForRecordList {
            var: "row".to_owned(),
            list_var: "xs".to_owned(),
            record_name: "Row".to_owned(),
            body: vec![PirStmt::Assign {
                ty: Ty::Int,
                line: 2,
                name: "n".to_owned(),
                op: AssignOp::Add,
                value: PirExpr::Int(1),
            }],
        },
    );
    let c = emit_c11(&m, None).expect("emit_c11");
    let out = fn_slice(&c, "static prpl_val_t prpl_fn_run(");
    assert!(out.contains("prpl_arena_mark_t _lmark"), "{out}");
    assert_eq!(out.matches("prpl_arena_rewind(_lmark").count(), 2, "{out}");
}

// Group E: stmt.rs — emit_binding_value, defaults, collection update, self-push guard

#[test]
fn stmt_binding_value_defaults_and_collection_update_guards() {
    let c = emit(
        "use `std/map`\n\
         type WithDef = { name: text, role: text = `guest` }\n\
         type NoDef = { x: int, y: int }\n\
         fn make_list(): list<int> { return [1] }\n\
         fn bump_map(mut m: data): int { return 1 }\n\
         fn bump_list(mut xs: list<int>): int {\n\
             xs = xs.push(9)\n\
             return 1\n\
         }\n\
         fn run(mut m: data, mut xs: list<int>): int {\n\
             let a = fill(3, 0)\n\
             let b = make_list()\n\
             let u: WithDef = { name: `ada` }\n\
             let p: NoDef = { x: 1, y: 2 }\n\
             m = map.set(m, `k`, 1)\n\
             m = map.set(m, `k`, bump_map(m))\n\
             xs = xs.push(bump_list(xs))\n\
             return 0\n\
         }\n\
         print(run(map.new(), []))",
    );
    let out = fn_slice(&c, "static prpl_val_t prpl_fn_run(");
    assert!(out.contains("pv_invoke_fill("), "{out}");
    assert!(
        !out.contains("pv_bind(PRPL_CALL_VALUE(pv_invoke_fill("),
        "{out}"
    );
    assert!(
        out.contains("pv_bind(PRPL_CALL_VALUE(prpl_fn_make_list("),
        "{out}"
    );
    assert_eq!(out.matches("pv_bind_rec_for_defaults(").count(), 1, "{out}");
    assert_eq!(out.matches("pv_map_update_reclaim(").count(), 1, "{out}");
    assert!(!out.contains("pv_self_push("), "{out}");
}
