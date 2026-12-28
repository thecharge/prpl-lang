//! Symbolic PIR expression, arithmetic overflow, IEEE 754 float, and `std/bits`
//! SMT-LIB2 lowering helpers (`Task 7.2`, `S-VER-3`).

pub(crate) mod guards;
mod words;

use crate::lower_pir::{ReturnState, SmtCtx, SymVal};
use crate::smtlib::{SmtSort, bv64_lit, fp64_lit};
use prpl_pir::{PirBound, PirExpr, PirRecordField};
use prpl_syntax::ast::{BinOp, UnaryOp};
use std::collections::BTreeMap;

fn scalar_range(
    ctx: &mut SmtCtx<'_>,
    value: SymVal,
    scalar: prpl_syntax::range_guard::Scalar,
    lo: Option<PirBound>,
    hi: Option<PirBound>,
    pc: &str,
) -> SymVal {
    if guards::kind(&scalar.entry(), &value).is_none() {
        return unsupported(ctx);
    }
    if let SymVal::Text(s) = &value {
        let size = bv_literal(i64::try_from(s.chars().count()).expect("text length fits i64"));
        check_scalar_range(ctx, &size, lo, hi, pc);
    } else {
        check_scalar_range(ctx, &value, lo, hi, pc);
    }
    value
}

/// Evaluate a PIR expression symbolically into an SMT-LIB2 `SymVal`.
pub(crate) fn eval_expr(
    ctx: &mut SmtCtx<'_>,
    expr: &PirExpr,
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    let value = match expr {
        PirExpr::CheckContract {
            expr,
            guard,
            fallible: false,
            ..
        } => {
            let value = eval_expr(ctx, expr, env, pc);
            guards::evaluate(ctx, guard, value, pc)
        }
        PirExpr::CheckRecord { expr, ranges, .. } => {
            let record = eval_expr(ctx, expr, env, pc);
            check_merged_range(ctx, &record, ranges, 0, pc);
            record
        }
        PirExpr::CheckRange {
            expr,
            scalar,
            lo,
            hi,
            ..
        } => {
            let value = eval_expr(ctx, expr, env, pc);
            scalar_range(ctx, value, *scalar, *lo, *hi, pc)
        }
        PirExpr::Word {
            format, operation, ..
        } => words::evaluate(ctx, *format, operation, env, pc),
        PirExpr::Unary { op, expr, .. } => eval_unary(ctx, *op, expr, env, pc),
        PirExpr::Binary {
            op, left, right, ..
        } => eval_binary(ctx, *op, left, right, env, pc),
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            let c = eval_expr(ctx, cond, env, pc);
            let c_bool = sym_val_as_bool(&c);
            let t_pc = smt_and(pc, &c_bool);
            let e_pc = smt_and(pc, &smt_not(&c_bool));
            let t = eval_expr(ctx, then_expr, env, &t_pc);
            let e = eval_expr(ctx, else_expr, env, &e_pc);
            merge_sym_val(ctx, &c_bool, &t, &e)
        }
        PirExpr::List { items, .. } => {
            let elems = items
                .iter()
                .map(|(_, e)| eval_expr(ctx, e, env, pc))
                .collect();
            SymVal::Array(elems)
        }
        PirExpr::RecordLit { fields, .. } => eval_record_lit(ctx, fields, env, pc),
        PirExpr::FieldExpr { base, field, .. } => {
            let b = eval_expr(ctx, base, env, pc);
            eval_field_lookup(ctx, Some(&b), field)
        }
        PirExpr::Index { base, index, .. } => eval_index(ctx, base, index, env, pc),
        PirExpr::Call { callee, args, .. } => eval_call(ctx, callee, args, env, pc),
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => eval_method_call(ctx, receiver, method, args, env, pc),
        atom => eval_atom(ctx, atom, env),
    };
    if ctx.unsupported.is_some() {
        ctx.locate_expr(expr);
    }
    value
}

fn eval_binary(
    ctx: &mut SmtCtx<'_>,
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    let lhs = eval_expr(ctx, left, env, pc);
    let condition = match op {
        BinOp::And => smt_and(pc, &sym_val_as_bool(&lhs)),
        BinOp::Or => smt_and(pc, &smt_not(&sym_val_as_bool(&lhs))),
        _ => pc.to_owned(),
    };
    let rhs = eval_expr(ctx, right, env, &condition);
    eval_binary_vals(ctx, op, &lhs, &rhs, pc)
}

fn eval_atom(ctx: &mut SmtCtx<'_>, atom: &PirExpr, env: &BTreeMap<String, SymVal>) -> SymVal {
    match atom {
        PirExpr::Field { base, field, .. } => eval_field_lookup(ctx, env.get(base), field),
        PirExpr::ListLen(name) => array_length(ctx, env.get(name)),
        PirExpr::Int(v) => bv_literal(*v),
        PirExpr::Float(v) => {
            ctx.uses_float = true;
            SymVal::Float64(fp64_lit(*v))
        }
        PirExpr::Bool(b) => SymVal::Bool(b.to_string()),
        PirExpr::Text(text) => SymVal::Text(text.clone()),
        PirExpr::Var(name, _) => env.get(name).cloned().unwrap_or_else(|| unsupported(ctx)),
        _ => unsupported(ctx),
    }
}

fn unsupported(ctx: &mut SmtCtx<'_>) -> SymVal {
    ctx.unsupported
        .get_or_insert(prpl_diag::error_text!(solver_expression));
    bv_literal(0)
}

/// A checked value must reach its use without a range fault on the active path.
fn check_bound(ctx: &mut SmtCtx<'_>, value: &SymVal, bound: PirBound, lower: bool, pc: &str) {
    let predicate = match value {
        SymVal::Bv64 {
            term, signed: true, ..
        } => ctx.bound_condition(term, SmtSort::Bv64 { signed: true }, bound, lower),
        SymVal::Float64(term) => ctx.bound_condition(term, SmtSort::Float64, bound, lower),
        _ => None,
    };
    if let Some(predicate) = predicate {
        ctx.assertions.push(smt_implies(&ctx.live(pc), &predicate));
    } else {
        unsupported(ctx);
    }
}

fn check_scalar_range(
    ctx: &mut SmtCtx<'_>,
    value: &SymVal,
    lo: Option<PirBound>,
    hi: Option<PirBound>,
    pc: &str,
) {
    for (bound, lower) in [(lo, true), (hi, false)] {
        if let Some(bound) = bound {
            check_bound(ctx, value, bound, lower, pc);
        }
    }
}

fn check_merged_range(
    ctx: &mut SmtCtx<'_>,
    value: &SymVal,
    rules: &[prpl_syntax::record_ranges::MergedRange],
    id: usize,
    pc: &str,
) {
    use prpl_syntax::record_ranges::MergedRange;
    match (&rules[id], value) {
        (MergedRange::Integer { lo, hi, .. }, SymVal::Bv64 { signed: true, .. }) => {
            check_bound(ctx, value, PirBound::Int(*lo), true, pc);
            check_bound(ctx, value, PirBound::Int(*hi), false, pc);
        }
        (MergedRange::Record(fields), SymVal::Record(record)) => {
            for field in fields {
                if let Some(item) = record.get(&field.name) {
                    check_merged_range(ctx, item, rules, field.target, pc);
                } else if !field.allow_absent {
                    ctx.assertions.push(smt_not(&ctx.live(pc)));
                }
            }
        }
        _ => ctx.assertions.push(smt_not(&ctx.live(pc))),
    }
}

fn array_length(ctx: &mut SmtCtx<'_>, value: Option<&SymVal>) -> SymVal {
    match value {
        Some(SymVal::Array(items)) => {
            bv_literal(i64::try_from(items.len()).expect("array length fits i64"))
        }
        _ => unsupported(ctx),
    }
}

fn bv_literal(n: i64) -> SymVal {
    SymVal::Bv64 {
        term: bv64_lit(n),
        signed: true,
        const_val: Some(n),
    }
}

fn eval_unary(
    ctx: &mut SmtCtx<'_>,
    op: UnaryOp,
    expr: &PirExpr,
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    let val = eval_expr(ctx, expr, env, pc);
    match (op, val) {
        (UnaryOp::Not, v) => SymVal::Bool(smt_not(&sym_val_as_bool(&v))),
        (
            UnaryOp::Complement,
            SymVal::Bv64 {
                term,
                signed,
                const_val,
            },
        ) => SymVal::Bv64 {
            term: ctx.def_tmp(SmtSort::Bv64 { signed }, &format!("(bvnot {term})")),
            signed,
            const_val: const_val.map(|n| !n),
        },
        (UnaryOp::Neg, SymVal::Float64(t)) => {
            let r = ctx.def_tmp(SmtSort::Float64, &format!("(fp.neg {t})"));
            SymVal::Float64(r)
        }
        (
            UnaryOp::Neg,
            SymVal::Bv64 {
                term,
                signed,
                const_val,
            },
        ) => {
            if signed {
                let ovf = format!("(= {term} {})", bv64_lit(i64::MIN));
                ctx.push_overflow(pc, &ovf);
            }
            let r = ctx.def_tmp(SmtSort::Bv64 { signed }, &format!("(bvneg {term})"));
            SymVal::Bv64 {
                term: r,
                signed,
                const_val: const_val.and_then(i64::checked_neg),
            }
        }
        (_, other) => other,
    }
}

/// Evaluate a binary operation over already-lowered symbolic operands.
pub(crate) fn eval_binary_vals(
    ctx: &mut SmtCtx<'_>,
    op: BinOp,
    lhs: &SymVal,
    rhs: &SymVal,
    pc: &str,
) -> SymVal {
    if op.is_comparison()
        && let Some(result) = words::mixed_comparison(ctx, op, lhs, rhs)
    {
        return result;
    }
    match op {
        BinOp::Eq => SymVal::Bool(eval_structural_eq(ctx, lhs, rhs)),
        BinOp::Ne => SymVal::Bool(smt_not(&eval_structural_eq(ctx, lhs, rhs))),
        BinOp::And => SymVal::Bool(smt_and(&sym_val_as_bool(lhs), &sym_val_as_bool(rhs))),
        BinOp::Or => SymVal::Bool(smt_or(&sym_val_as_bool(lhs), &sym_val_as_bool(rhs))),
        BinOp::Pow if matches!(lhs, SymVal::Float64(_)) || matches!(rhs, SymVal::Float64(_)) => {
            ctx.unsupported = Some(prpl_diag::error_text!(solver_float_power));
            SymVal::Float64(fp64_lit(0.0))
        }
        _ => match (lhs, rhs) {
            (SymVal::Float64(l), SymVal::Float64(r)) => eval_fp_binop(ctx, op, l, r),
            (
                SymVal::Bv64 {
                    term: lt,
                    signed: ls,
                    const_val: lc,
                },
                SymVal::Bv64 {
                    term: rt,
                    signed: rs,
                    const_val: rc,
                },
            ) => eval_bv_binop(
                ctx,
                op,
                BvOperand {
                    term: lt,
                    const_val: *lc,
                },
                BvOperand {
                    term: rt,
                    const_val: *rc,
                },
                *ls && *rs,
                pc,
            ),
            _ => unsupported(ctx),
        },
    }
}

fn eval_fp_binop(ctx: &mut SmtCtx<'_>, op: BinOp, l: &str, r: &str) -> SymVal {
    ctx.uses_float = true;
    match op {
        BinOp::Add => {
            SymVal::Float64(ctx.def_tmp(SmtSort::Float64, &format!("(fp.add RNE {l} {r})")))
        }
        BinOp::Sub => {
            SymVal::Float64(ctx.def_tmp(SmtSort::Float64, &format!("(fp.sub RNE {l} {r})")))
        }
        BinOp::Mul => {
            SymVal::Float64(ctx.def_tmp(SmtSort::Float64, &format!("(fp.mul RNE {l} {r})")))
        }
        BinOp::Div => {
            SymVal::Float64(ctx.def_tmp(SmtSort::Float64, &format!("(fp.div RNE {l} {r})")))
        }
        BinOp::Lt => SymVal::Bool(ctx.def_tmp(SmtSort::Bool, &format!("(fp.lt {l} {r})"))),
        BinOp::Le => SymVal::Bool(ctx.def_tmp(SmtSort::Bool, &format!("(fp.leq {l} {r})"))),
        BinOp::Gt => SymVal::Bool(ctx.def_tmp(SmtSort::Bool, &format!("(fp.gt {l} {r})"))),
        BinOp::Ge => SymVal::Bool(ctx.def_tmp(SmtSort::Bool, &format!("(fp.geq {l} {r})"))),
        _ => SymVal::Bool("false".to_owned()),
    }
}

#[derive(Clone, Copy)]
struct BvOperand<'a> {
    term: &'a str,
    const_val: Option<i64>,
}

fn eval_bv_binop(
    ctx: &mut SmtCtx<'_>,
    op: BinOp,
    lhs: BvOperand<'_>,
    rhs: BvOperand<'_>,
    signed: bool,
    pc: &str,
) -> SymVal {
    let (l, r, lc, rc) = (lhs.term, rhs.term, lhs.const_val, rhs.const_val);
    let sort = SmtSort::Bv64 { signed };
    match op {
        BinOp::Add => {
            if signed {
                emit_sadd_ovf(ctx, l, r, pc);
            }
            let t = ctx.def_tmp(sort, &format!("(bvadd {l} {r})"));
            SymVal::Bv64 {
                term: t,
                signed,
                const_val: lc.zip(rc).and_then(|(a, b)| a.checked_add(b)),
            }
        }
        BinOp::Sub => {
            if signed {
                emit_ssub_ovf(ctx, l, r, pc);
            }
            let t = ctx.def_tmp(sort, &format!("(bvsub {l} {r})"));
            SymVal::Bv64 {
                term: t,
                signed,
                const_val: lc.zip(rc).and_then(|(a, b)| a.checked_sub(b)),
            }
        }
        BinOp::Mul => {
            if signed {
                emit_smul_ovf(ctx, l, r, pc);
            }
            let t = ctx.def_tmp(sort, &format!("(bvmul {l} {r})"));
            SymVal::Bv64 {
                term: t,
                signed,
                const_val: lc.zip(rc).and_then(|(a, b)| a.checked_mul(b)),
            }
        }
        BinOp::Pow => eval_integer_power(ctx, lhs, rhs, signed, pc),
        BinOp::Bit(bit) => {
            if bit.is_shift() {
                ctx.push_overflow(pc, &format!("(bvugt {r} (_ bv{} 64))", bit.limit()));
            }
            let symbol = crate::smtlib::bit_symbol(bit);
            SymVal::Bv64 {
                term: ctx.def_tmp(sort, &format!("({symbol} {l} {r})")),
                signed,
                const_val: lc.zip(rc).and_then(|(a, b)| bit.apply(a, b)),
            }
        }
        BinOp::Div | BinOp::Rem => eval_bv_division(ctx, op, lhs, rhs, signed, pc),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let cmp = bv_comparison(op, signed);
            SymVal::Bool(ctx.def_tmp(SmtSort::Bool, &format!("({cmp} {l} {r})")))
        }
        _ => SymVal::Bool("false".to_owned()),
    }
}

fn eval_bv_division(
    ctx: &mut SmtCtx<'_>,
    op: BinOp,
    lhs: BvOperand<'_>,
    rhs: BvOperand<'_>,
    signed: bool,
    pc: &str,
) -> SymVal {
    let (l, r) = (lhs.term, rhs.term);
    if signed {
        emit_sdiv_ovf(ctx, l, r, pc);
    }
    let div = op == BinOp::Div;
    let symbol = match (div, signed) {
        (true, true) => "bvsdiv",
        (true, false) => "bvudiv",
        (false, true) => "bvsrem",
        (false, false) => "bvurem",
    };
    SymVal::Bv64 {
        term: ctx.def_tmp(SmtSort::Bv64 { signed }, &format!("({symbol} {l} {r})")),
        signed,
        const_val: lhs.const_val.zip(rhs.const_val).and_then(|(a, b)| {
            if div {
                a.checked_div(b)
            } else {
                a.checked_rem(b)
            }
        }),
    }
}

fn eval_integer_power(
    ctx: &mut SmtCtx<'_>,
    lhs: BvOperand<'_>,
    rhs: BvOperand<'_>,
    signed: bool,
    pc: &str,
) -> SymVal {
    if signed {
        let valid = crate::power::signed_power_valid(lhs.term, rhs.term, rhs.const_val);
        ctx.push_overflow(pc, &smt_not(&valid));
    }
    let power = crate::power::power_term(lhs.term, rhs.term, rhs.const_val, signed);
    SymVal::Bv64 {
        term: ctx.def_tmp(SmtSort::Bv64 { signed }, &power),
        signed,
        const_val: None,
    }
}

fn bv_comparison(op: BinOp, signed: bool) -> &'static str {
    match (op, signed) {
        (BinOp::Lt, true) => "bvslt",
        (BinOp::Le, true) => "bvsle",
        (BinOp::Gt, true) => "bvsgt",
        (BinOp::Ge, true) => "bvsge",
        (BinOp::Lt, false) => "bvult",
        (BinOp::Le, false) => "bvule",
        (BinOp::Gt, false) => "bvugt",
        (BinOp::Ge, false) => "bvuge",
        _ => unreachable!(),
    }
}

fn emit_sadd_ovf(ctx: &mut SmtCtx<'_>, l: &str, r: &str, pc: &str) {
    let ovf = format!(
        "(let ((s (bvadd ((_ sign_extend 1) {l}) ((_ sign_extend 1) {r})))) \
         (not (= ((_ extract 64 64) s) ((_ extract 63 63) s))))"
    );
    ctx.push_overflow(pc, &ovf);
}

fn emit_ssub_ovf(ctx: &mut SmtCtx<'_>, l: &str, r: &str, pc: &str) {
    let ovf = format!(
        "(let ((d (bvsub ((_ sign_extend 1) {l}) ((_ sign_extend 1) {r})))) \
         (not (= ((_ extract 64 64) d) ((_ extract 63 63) d))))"
    );
    ctx.push_overflow(pc, &ovf);
}

fn emit_smul_ovf(ctx: &mut SmtCtx<'_>, l: &str, r: &str, pc: &str) {
    let ovf = format!(
        "(let ((p (bvmul ((_ sign_extend 64) {l}) ((_ sign_extend 64) {r})))) \
         (not (= p ((_ sign_extend 64) ((_ extract 63 0) p)))))"
    );
    ctx.push_overflow(pc, &ovf);
}

fn emit_sdiv_ovf(ctx: &mut SmtCtx<'_>, l: &str, r: &str, pc: &str) {
    ctx.zero_checks
        .push(smt_and(&ctx.live(pc), &format!("(= {r} {})", bv64_lit(0))));
    let ovf = format!(
        "(and (= {l} {}) (= {r} {}))",
        bv64_lit(i64::MIN),
        bv64_lit(-1)
    );
    ctx.push_overflow(pc, &ovf);
}

fn eval_structural_eq(ctx: &mut SmtCtx<'_>, lhs: &SymVal, rhs: &SymVal) -> String {
    match (lhs, rhs) {
        (SymVal::Text(left), SymVal::Text(right)) => (left == right).to_string(),
        (SymVal::Text(_), _) | (_, SymVal::Text(_)) => {
            unsupported(ctx);
            "false".to_owned()
        }
        (SymVal::Bv64 { term: l, .. }, SymVal::Bv64 { term: r, .. }) => {
            ctx.def_tmp(SmtSort::Bool, &format!("(= {l} {r})"))
        }
        (SymVal::Float64(l), SymVal::Float64(r)) => {
            ctx.def_tmp(SmtSort::Bool, &format!("(fp.eq {l} {r})"))
        }
        (SymVal::Bool(l), SymVal::Bool(r)) => ctx.def_tmp(SmtSort::Bool, &format!("(= {l} {r})")),
        (SymVal::Array(la), SymVal::Array(ra)) => {
            if la.len() != ra.len() {
                return "false".to_owned();
            }
            let parts: Vec<String> = la
                .iter()
                .zip(ra.iter())
                .map(|(a, b)| eval_structural_eq(ctx, a, b))
                .collect();
            join_and(ctx, &parts)
        }
        (SymVal::Record(lm), SymVal::Record(rm)) => {
            if lm.len() != rm.len() {
                return "false".to_owned();
            }
            let mut parts = Vec::with_capacity(lm.len());
            for (k, lv) in lm {
                let Some(rv) = rm.get(k) else {
                    return "false".to_owned();
                };
                parts.push(eval_structural_eq(ctx, lv, rv));
            }
            join_and(ctx, &parts)
        }
        _ => "false".to_owned(),
    }
}

fn eval_record_lit(
    ctx: &mut SmtCtx<'_>,
    fields: &[PirRecordField],
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    let mut map = BTreeMap::new();
    for f in fields {
        match f {
            PirRecordField::Spread(expr) => {
                if let SymVal::Record(src) = eval_expr(ctx, expr, env, pc) {
                    map.extend(src);
                } else {
                    unsupported(ctx);
                }
            }
            PirRecordField::Field { name, value } => {
                map.insert(name.clone(), eval_expr(ctx, value, env, pc));
            }
        }
    }
    SymVal::Record(map)
}

fn eval_field_lookup(ctx: &mut SmtCtx<'_>, val: Option<&SymVal>, field: &str) -> SymVal {
    if let Some(SymVal::Record(map)) = val
        && let Some(v) = map.get(field)
    {
        return v.clone();
    }
    unsupported(ctx)
}

fn eval_index(
    ctx: &mut SmtCtx<'_>,
    base: &PirExpr,
    index: &PirExpr,
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    let arr = eval_expr(ctx, base, env, pc);
    let idx = eval_expr(ctx, index, env, pc);
    let SymVal::Array(elems) = arr else {
        return unsupported(ctx);
    };
    let Some(offset) = checked_offset(ctx, idx, elems.len(), pc) else {
        return unsupported(ctx);
    };
    read_offset(ctx, elems, &offset)
}

/// Reads and replacements use the same signed indexing and bounds obligation.
pub(crate) fn checked_offset(
    ctx: &mut SmtCtx<'_>,
    idx: SymVal,
    len: usize,
    pc: &str,
) -> Option<String> {
    let SymVal::Bv64 { term, signed, .. } = idx else {
        return None;
    };
    let length = bv64_lit(i64::try_from(len).ok()?);
    let offset = if signed {
        ctx.def_tmp(
            SmtSort::Bv64 { signed },
            &format!(
                "(ite (bvslt {term} {}) (bvadd {term} {length}) {term})",
                bv64_lit(0)
            ),
        )
    } else {
        term
    };
    ctx.assertions.push(smt_implies(
        &ctx.live(pc),
        &format!("(bvult {offset} {length})"),
    ));
    Some(offset)
}

fn read_offset(ctx: &mut SmtCtx<'_>, elems: Vec<SymVal>, offset: &str) -> SymVal {
    let mut entries = elems.into_iter().enumerate().rev();
    let Some((_, mut result)) = entries.next() else {
        return bv_literal(0);
    };
    for (i, element) in entries {
        let i = bv64_lit(i64::try_from(i).expect("index fits i64"));
        result = merge_sym_val(ctx, &format!("(= {offset} {i})"), &element, &result);
    }
    result
}

fn eval_call(
    ctx: &mut SmtCtx<'_>,
    callee: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    let Some(fd) = ctx.fns.get(callee).copied() else {
        if let ("len", [value]) = (callee, args) {
            let value = eval_expr(ctx, value, env, pc);
            return array_length(ctx, Some(&value));
        }
        if let ("div", [left, right]) = (callee, args) {
            let lhs = eval_expr(ctx, left, env, pc);
            let rhs = eval_expr(ctx, right, env, pc);
            return eval_binary_vals(ctx, BinOp::Div, &lhs, &rhs, pc);
        }
        return unsupported(ctx);
    };
    if ctx.call_depth >= ctx.unroll_bound {
        return unsupported(ctx);
    }
    let mut fn_env = BTreeMap::new();
    for ((pname, _), arg_expr) in fd.params.iter().zip(args.iter()) {
        let val = eval_expr(ctx, arg_expr, env, pc);
        fn_env.insert(pname.clone(), val);
    }
    ctx.call_depth += 1;
    let mut fn_ret = ReturnState::default();
    ctx.exec_stmts(&fd.body, &mut fn_env, pc, &mut fn_ret);
    ctx.call_depth -= 1;
    fn_ret.value.unwrap_or_else(|| SymVal::Bv64 {
        term: bv64_lit(0),
        signed: true,
        const_val: Some(0),
    })
}

fn eval_method_call(
    ctx: &mut SmtCtx<'_>,
    receiver: &PirExpr,
    method: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    let recv_name = match receiver {
        PirExpr::Var(name, _) => name.as_str(),
        _ => "",
    };
    if recv_name == "bits" {
        return eval_bits_method(ctx, method, args, env, pc);
    }
    if recv_name == "math" {
        return eval_math_method(ctx, method, args, env, pc);
    }
    if method == "len"
        && let SymVal::Array(elems) = eval_expr(ctx, receiver, env, pc)
    {
        return array_length(ctx, Some(&SymVal::Array(elems)));
    }
    unsupported(ctx)
}

fn eval_bits_method(
    ctx: &mut SmtCtx<'_>,
    method: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    let vals: Vec<String> = args
        .iter()
        .map(|a| sym_val_as_bv64(&eval_expr(ctx, a, env, pc)))
        .collect();
    match (method, vals.as_slice()) {
        ("add_carry", [a, b, c]) => eval_bits_wide_pair(ctx, "bvadd", a, b, c, "sum", "carry"),
        ("sub_borrow", [a, b, bor]) => {
            eval_bits_wide_pair(ctx, "bvsub", a, b, bor, "diff", "borrow")
        }
        ("band" | "bor" | "bxor" | "shl" | "shr", [a, b]) => {
            let op = match method {
                "band" => "bvand",
                "bor" => "bvor",
                "bxor" => "bvxor",
                "shl" => "bvshl",
                _ => "bvlshr",
            };
            let t = ctx.def_tmp(SmtSort::Bv64 { signed: false }, &format!("({op} {a} {b})"));
            SymVal::Bv64 {
                term: t,
                signed: false,
                const_val: None,
            }
        }
        ("bnot", [a]) => {
            let t = ctx.def_tmp(SmtSort::Bv64 { signed: false }, &format!("(bvnot {a})"));
            SymVal::Bv64 {
                term: t,
                signed: false,
                const_val: None,
            }
        }
        _ => unsupported(ctx),
    }
}

fn eval_bits_wide_pair(
    ctx: &mut SmtCtx<'_>,
    op: &str,
    a: &str,
    b: &str,
    c: &str,
    lo_field: &str,
    hi_field: &str,
) -> SymVal {
    let wide = format!(
        "({op} ({op} ((_ zero_extend 1) {a}) ((_ zero_extend 1) {b})) ((_ zero_extend 1) {c}))"
    );
    let lo = ctx.def_tmp(
        SmtSort::Bv64 { signed: false },
        &format!("((_ extract 63 0) {wide})"),
    );
    let hi = ctx.def_tmp(
        SmtSort::Bv64 { signed: false },
        &format!("((_ zero_extend 63) ((_ extract 64 64) {wide}))"),
    );
    let mut rec = BTreeMap::new();
    rec.insert(
        lo_field.to_owned(),
        SymVal::Bv64 {
            term: lo,
            signed: false,
            const_val: None,
        },
    );
    rec.insert(
        hi_field.to_owned(),
        SymVal::Bv64 {
            term: hi,
            signed: false,
            const_val: None,
        },
    );
    SymVal::Record(rec)
}

fn eval_math_method(
    ctx: &mut SmtCtx<'_>,
    method: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, SymVal>,
    pc: &str,
) -> SymVal {
    match (method, args) {
        ("abs", [a]) => match eval_expr(ctx, a, env, pc) {
            SymVal::Float64(t) => {
                SymVal::Float64(ctx.def_tmp(SmtSort::Float64, &format!("(fp.abs {t})")))
            }
            SymVal::Bv64 { term, signed, .. } => {
                let zero = bv64_lit(0);
                let t = ctx.def_tmp(
                    SmtSort::Bv64 { signed },
                    &format!("(ite (bvslt {term} {zero}) (bvneg {term}) {term})"),
                );
                SymVal::Bv64 {
                    term: t,
                    signed,
                    const_val: None,
                }
            }
            other => other,
        },
        ("min" | "max", [a, b]) => {
            let va = eval_expr(ctx, a, env, pc);
            let vb = eval_expr(ctx, b, env, pc);
            let cmp_op = if method == "min" {
                BinOp::Le
            } else {
                BinOp::Ge
            };
            let cond = sym_val_as_bool(&eval_binary_vals(ctx, cmp_op, &va, &vb, pc));
            merge_sym_val(ctx, &cond, &va, &vb)
        }
        _ => unsupported(ctx),
    }
}

/// Merge two symbolic values under an SMT boolean condition via `(ite cond t e)`.
pub(crate) fn merge_sym_val(
    ctx: &mut SmtCtx<'_>,
    cond: &str,
    then_val: &SymVal,
    else_val: &SymVal,
) -> SymVal {
    match (then_val, else_val) {
        (SymVal::Text(left), SymVal::Text(right)) if left == right => then_val.clone(),
        (
            SymVal::Bv64 {
                term: t,
                signed: ts,
                ..
            },
            SymVal::Bv64 {
                term: e,
                signed: es,
                ..
            },
        ) => {
            let signed = *ts && *es;
            let merged = ctx.def_tmp(SmtSort::Bv64 { signed }, &format!("(ite {cond} {t} {e})"));
            SymVal::Bv64 {
                term: merged,
                signed,
                const_val: None,
            }
        }
        (SymVal::Float64(t), SymVal::Float64(e)) => {
            SymVal::Float64(ctx.def_tmp(SmtSort::Float64, &format!("(ite {cond} {t} {e})")))
        }
        (SymVal::Bool(t), SymVal::Bool(e)) => {
            SymVal::Bool(ctx.def_tmp(SmtSort::Bool, &format!("(ite {cond} {t} {e})")))
        }
        (SymVal::Array(ta), SymVal::Array(ea)) if ta.len() == ea.len() => SymVal::Array(
            ta.iter()
                .zip(ea)
                .map(|(a, b)| merge_sym_val(ctx, cond, a, b))
                .collect(),
        ),
        (SymVal::Record(tm), SymVal::Record(em)) if tm.keys().eq(em.keys()) => SymVal::Record(
            tm.iter()
                .zip(em.values())
                .map(|((name, t), e)| (name.clone(), merge_sym_val(ctx, cond, t, e)))
                .collect(),
        ),
        _ => unsupported(ctx),
    }
}

pub(crate) fn sym_val_as_bool(val: &SymVal) -> String {
    match val {
        SymVal::Bool(t) => t.clone(),
        _ => "false".to_owned(),
    }
}

fn sym_val_as_bv64(val: &SymVal) -> String {
    match val {
        SymVal::Bv64 { term, .. } => term.clone(),
        _ => bv64_lit(0),
    }
}

pub(crate) fn smt_not(a: &str) -> String {
    format!("(not {a})")
}

pub(crate) fn smt_and(a: &str, b: &str) -> String {
    format!("(and {a} {b})")
}

pub(crate) fn smt_or(a: &str, b: &str) -> String {
    format!("(or {a} {b})")
}

pub(crate) fn smt_implies(pc: &str, goal: &str) -> String {
    format!("(=> {pc} {goal})")
}

fn join_and(ctx: &mut SmtCtx<'_>, parts: &[String]) -> String {
    match parts {
        [] => "true".to_owned(),
        [one] => one.clone(),
        many => ctx.def_tmp(SmtSort::Bool, &format!("(and {})", many.join(" "))),
    }
}
