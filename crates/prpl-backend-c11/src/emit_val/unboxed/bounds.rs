//! Sound static integer range & constant-length vector analysis for unboxed C11 emission.
//!
//! Enables provably safe bounds-check elision on `fill(CONST_N, ...)` lists and
//! unsigned constant-divisor lowering for non-negative `%` and `div` expressions.

use prpl_pir::{PirExpr, PirStmt};
use prpl_syntax::ast::BinOp;
use std::collections::{BTreeMap, BTreeSet};

/// Collect all local variable names that are mutated anywhere in `stmts`.
pub(super) fn collect_mutated_vars(stmts: &[PirStmt], out: &mut BTreeSet<String>) {
    for stmt in stmts {
        match stmt {
            PirStmt::Assign { name, .. } => {
                out.insert(name.clone());
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                collect_mutated_vars(then_body, out);
                collect_mutated_vars(else_body, out);
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::Forever { body } => collect_mutated_vars(body, out),
            PirStmt::Let { .. }
            | PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
    }
}

/// Extract the constant length `N > 0` if `expr` is `fill(N, _)` or `for _ in 0..N { yield c }`.
pub(super) fn fill_const_len(expr: &PirExpr) -> Option<i64> {
    if let PirExpr::Call { callee, args, .. } = expr
        && callee == "fill"
        && args.len() == 2
        && let PirExpr::Int(n) = args[0]
        && n > 0
    {
        return Some(n);
    }
    if let Some((PirExpr::Int(n), _)) = super::algo::match_const_for_yield(expr)
        && *n > 0
    {
        return Some(*n);
    }
    None
}

/// Extract the symbolic length variable `v` if `expr` is `fill(v, _)` or `for _ in 0..v { yield c }`.
pub(super) fn fill_sym_len(expr: &PirExpr) -> Option<String> {
    if let PirExpr::Call { callee, args, .. } = expr
        && callee == "fill"
        && args.len() == 2
        && let PirExpr::Var(v, _) = &args[0]
    {
        return Some(v.clone());
    }
    if let Some((PirExpr::Var(v, _), _)) = super::algo::match_const_for_yield(expr) {
        return Some(v.clone());
    }
    None
}

/// Sound static `[lo, hi]` interval for `expr` given immutable variable bounds.
pub(super) fn expr_bounds(
    expr: &PirExpr,
    bounds: &BTreeMap<String, (i64, i64)>,
) -> Option<(i64, i64)> {
    match expr {
        PirExpr::Int(n) => Some((*n, *n)),
        PirExpr::Var(name, _) => bounds.get(name).copied(),
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => method_bounds(receiver, method, args, bounds),
        PirExpr::Binary {
            op, left, right, ..
        } => binary_bounds(*op, left, right, bounds),
        PirExpr::Call { callee, args, .. } if callee == "div" && args.len() == 2 => {
            let (la, ha) = expr_bounds(&args[0], bounds)?;
            if let PirExpr::Int(c) = args[1]
                && la >= 0
                && c > 0
            {
                return Some((la / c, ha / c));
            }
            None
        }
        _ => None,
    }
}

/// Return `true` when `left op right` cannot overflow `i64` under `bounds`.
pub(super) fn arith_cannot_overflow(
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    bounds: &BTreeMap<String, (i64, i64)>,
) -> bool {
    let (Some((la, ha)), Some((lb, hb))) = (expr_bounds(left, bounds), expr_bounds(right, bounds))
    else {
        return false;
    };
    match op {
        BinOp::Add => la.checked_add(lb).is_some() && ha.checked_add(hb).is_some(),
        BinOp::Sub => la.checked_sub(hb).is_some() && ha.checked_sub(lb).is_some(),
        BinOp::Mul => {
            la.checked_mul(lb).is_some()
                && la.checked_mul(hb).is_some()
                && ha.checked_mul(lb).is_some()
                && ha.checked_mul(hb).is_some()
        }
        _ => false,
    }
}

/// If `value` is `div(v, K) * K` for `K > 0` where `v` is bounded in `0..L`, return `Some(L)`.
pub(super) fn sym_aligned_down(
    value: &PirExpr,
    sym_loop_vars: &BTreeMap<String, String>,
) -> Option<String> {
    let PirExpr::Binary {
        op: BinOp::Mul,
        left,
        right,
        ..
    } = value
    else {
        return None;
    };
    let (PirExpr::Call { callee, args, .. }, PirExpr::Int(k)) = (left.as_ref(), right.as_ref())
    else {
        return None;
    };
    if callee != "div" || *k <= 0 || args.len() != 2 {
        return None;
    }
    if let (PirExpr::Var(v, _), PirExpr::Int(k2)) = (&args[0], &args[1])
        && *k2 == *k
    {
        return sym_loop_vars.get(v).cloned();
    }
    None
}

/// Compute `var_bounds` entry for a `ForRange` induction variable with non-negative `start`.
pub(super) fn range_var_bounds(
    start: &PirExpr,
    end: &PirExpr,
    inclusive: bool,
    env: &BTreeMap<String, super::UTy>,
    consts: &BTreeMap<String, super::consts::ModuleConst>,
    bounds: &BTreeMap<String, (i64, i64)>,
) -> Option<(i64, i64)> {
    let lo = super::consts::const_int_expr(start, env, consts)
        .or_else(|| expr_bounds(start, bounds).map(|(l, _)| l))?;
    if lo < 0 {
        return None;
    }
    let hi_opt = super::consts::const_int_expr(end, env, consts)
        .or_else(|| expr_bounds(end, bounds).map(|(_, h)| h));
    if let Some(hi) = hi_opt {
        let upper = if inclusive { hi } else { hi.saturating_sub(1) };
        if upper >= lo {
            return Some((lo, upper));
        }
        return None;
    }
    Some((lo, i64::MAX - 1))
}

fn tighten_var(bounds: &mut BTreeMap<String, (i64, i64)>, name: &str, lo: i64, hi: i64) {
    let (cur_lo, cur_hi) = bounds.get(name).copied().unwrap_or((i64::MIN, i64::MAX));
    let new_lo = cur_lo.max(lo);
    let new_hi = cur_hi.min(hi);
    if new_lo <= new_hi {
        bounds.insert(name.to_owned(), (new_lo, new_hi));
    }
}

/// Apply sound post-guard bounds after an early-return `if !cond { return ... }`.
pub(super) fn apply_post_guard(
    stmt: &PirStmt,
    mutated: &BTreeSet<String>,
    bounds: &mut BTreeMap<String, (i64, i64)>,
) {
    if let PirStmt::If {
        cond,
        then_body,
        else_body,
    } = stmt
        && else_body.is_empty()
        && matches!(then_body.last(), Some(PirStmt::Return(_)))
        && let PirExpr::Unary {
            op: prpl_syntax::ast::UnaryOp::Not,
            expr: inner,
            ..
        } = cond
    {
        apply_conjunction_bounds(inner, mutated, bounds);
    }
}

/// Extract sound interval bounds from a conjunction of comparisons `cond` (e.g. after `if !cond { return }`).
pub(super) fn apply_conjunction_bounds(
    cond: &PirExpr,
    mutated: &BTreeSet<String>,
    bounds: &mut BTreeMap<String, (i64, i64)>,
) {
    let PirExpr::Binary {
        op, left, right, ..
    } = cond
    else {
        return;
    };
    if *op == BinOp::And {
        apply_conjunction_bounds(left, mutated, bounds);
        apply_conjunction_bounds(right, mutated, bounds);
        return;
    }
    if let PirExpr::Var(name, _) = left.as_ref()
        && !mutated.contains(name)
        && let Some((rlo, rhi)) = expr_bounds(right, bounds)
    {
        match op {
            BinOp::Ge => tighten_var(bounds, name, rlo, i64::MAX),
            BinOp::Gt if rlo < i64::MAX => tighten_var(bounds, name, rlo + 1, i64::MAX),
            BinOp::Le => tighten_var(bounds, name, i64::MIN, rhi),
            BinOp::Lt if rhi > i64::MIN => tighten_var(bounds, name, i64::MIN, rhi - 1),
            BinOp::Eq => tighten_var(bounds, name, rlo, rhi),
            _ => {}
        }
    }
}

/// Return `true` when `index` is `v - 1` for `v` in `0..L` with `v >= 1` and `base` has length `L`.
pub(super) fn sym_pred_in_bounds(
    base: &PirExpr,
    index: &PirExpr,
    sym_lens: &BTreeMap<String, String>,
    sym_loop_vars: &BTreeMap<String, String>,
    bounds: &BTreeMap<String, (i64, i64)>,
) -> bool {
    let (
        PirExpr::Var(bname, _),
        PirExpr::Binary {
            op: BinOp::Sub,
            left,
            right,
            ..
        },
    ) = (base, index)
    else {
        return false;
    };
    let (PirExpr::Var(vname, _), PirExpr::Int(1)) = (left.as_ref(), right.as_ref()) else {
        return false;
    };
    bounds.get(vname).is_some_and(|(lo, _)| *lo >= 1)
        && sym_lens
            .get(bname)
            .is_some_and(|l| sym_loop_vars.get(vname) == Some(l))
}

fn bits_and_bounds(args: &[PirExpr]) -> Option<(i64, i64)> {
    if let PirExpr::Int(mask) = args[1]
        && mask >= 0
    {
        return Some((0, mask));
    }
    if let PirExpr::Int(mask) = args[0]
        && mask >= 0
    {
        return Some((0, mask));
    }
    None
}

fn bits_shr_bounds(args: &[PirExpr], bounds: &BTreeMap<String, (i64, i64)>) -> Option<(i64, i64)> {
    let PirExpr::Int(shift) = args[1] else {
        return None;
    };
    if !(1..=63).contains(&shift) {
        return None;
    }
    let sh = u32::try_from(shift).expect("shift in 1..=63");
    let max = i64::try_from(u64::MAX >> sh).unwrap_or(i64::MAX);
    match expr_bounds(&args[0], bounds) {
        Some((la, ha)) if la >= 0 => Some((la >> sh, ha >> sh)),
        _ => Some((0, max)),
    }
}

fn bits_shl_bounds(args: &[PirExpr], bounds: &BTreeMap<String, (i64, i64)>) -> Option<(i64, i64)> {
    let (la, ha) = expr_bounds(&args[0], bounds)?;
    let PirExpr::Int(shift) = args[1] else {
        return None;
    };
    if la < 0 || !(0..=62).contains(&shift) {
        return None;
    }
    let sh = u32::try_from(shift).expect("shift in 0..=62");
    let hi = ha.checked_mul(1_i64 << sh)?;
    let lo = la << sh;
    Some((lo, hi))
}

fn bits_pair_bounds(
    method: &str,
    args: &[PirExpr],
    bounds: &BTreeMap<String, (i64, i64)>,
) -> Option<(i64, i64)> {
    let (la, ha) = expr_bounds(&args[0], bounds)?;
    let (lb, hb) = expr_bounds(&args[1], bounds)?;
    match method {
        "or" if la >= 0 && lb >= 0 => {
            // Any bit below the highest possible bit can be set by either operand.
            let bits = ha.max(hb).cast_unsigned();
            let mask = u64::MAX.checked_shr(bits.leading_zeros()).unwrap_or(0);
            Some((0, mask.cast_signed()))
        }
        "wrap_add" => Some((la.checked_add(lb)?, ha.checked_add(hb)?)),
        _ => None,
    }
}

fn method_bounds(
    receiver: &PirExpr,
    method: &str,
    args: &[PirExpr],
    bounds: &BTreeMap<String, (i64, i64)>,
) -> Option<(i64, i64)> {
    let PirExpr::Var(mod_name, _) = receiver else {
        return None;
    };
    if mod_name != "bits" || args.len() != 2 {
        return None;
    }
    match method {
        "and" => bits_and_bounds(args),
        "shr" => bits_shr_bounds(args, bounds),
        "shl" => bits_shl_bounds(args, bounds),
        "or" | "wrap_add" => bits_pair_bounds(method, args, bounds),
        _ => None,
    }
}

fn bit_and_bounds(
    left: &PirExpr,
    right: &PirExpr,
    bounds: &BTreeMap<String, (i64, i64)>,
) -> Option<(i64, i64)> {
    let nonneg_const = |expr: &PirExpr| {
        expr_bounds(expr, bounds).and_then(|(lo, hi)| (lo == hi && lo >= 0).then_some((0, lo)))
    };
    nonneg_const(right).or_else(|| nonneg_const(left))
}

fn binary_bounds(
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    bounds: &BTreeMap<String, (i64, i64)>,
) -> Option<(i64, i64)> {
    if op == BinOp::Bit(prpl_syntax::bitwise::BitOp::And) {
        return bit_and_bounds(left, right, bounds);
    }
    let (la, ha) = expr_bounds(left, bounds)?;
    let (lb, hb) = expr_bounds(right, bounds)?;
    match op {
        BinOp::Rem if la >= 0 && lb == hb && lb > 0 => Some((0, lb - 1)),
        BinOp::Add => Some((la.checked_add(lb)?, ha.checked_add(hb)?)),
        BinOp::Sub => Some((la.checked_sub(hb)?, ha.checked_sub(lb)?)),
        _ => None,
    }
}

/// Returns `true` when `index` is statically guaranteed to lie inside `0..const_len` of `base`.
pub(super) fn index_in_bounds(
    base: &PirExpr,
    index: &PirExpr,
    const_lens: &BTreeMap<String, i64>,
    bounds: &BTreeMap<String, (i64, i64)>,
) -> bool {
    let PirExpr::Var(bname, _) = base else {
        return false;
    };
    let Some(&len) = const_lens.get(bname) else {
        return false;
    };
    let Some((lo, hi)) = expr_bounds(index, bounds) else {
        return false;
    };
    lo >= 0 && hi < len
}

fn range_len_target(end: &PirExpr) -> Option<&str> {
    match end {
        PirExpr::ListLen(name) => Some(name.as_str()),
        PirExpr::Call { callee, args, .. } if callee == "len" => match args.as_slice() {
            [PirExpr::Var(name, _)] => Some(name.as_str()),
            _ => None,
        },
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } if method == "len" && args.is_empty() => match receiver.as_ref() {
            PirExpr::Var(name, _) => Some(name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// Certify PCO `BoundsCheckElision` for `0..len(arr)` and hoist a wide `restrict` column pointer.
pub(super) fn enter_pco_range(
    ctx: &mut super::UEmitCtx<'_>,
    out: &mut String,
    pad: &str,
    var: &str,
    (start, end, inclusive): (&PirExpr, &PirExpr, bool),
    body: &[PirStmt],
    env: &BTreeMap<String, super::UTy>,
) -> (Option<String>, Option<String>) {
    use std::fmt::Write as _;
    if inclusive || !matches!(start, PirExpr::Int(0)) || ctx.mutated.contains(var) {
        return (ctx.pco_bounds.remove(var), None);
    }
    let Some(arr) = range_len_target(end) else {
        return (ctx.pco_bounds.remove(var), None);
    };
    if ctx.mutated.contains(arr) || super::lists::body_passes_mut(body, arr, ctx.sigs) {
        return (ctx.pco_bounds.remove(var), None);
    }
    let mut ledger = prpl_opt::PcoLedger::new();
    if !ledger.select_if_proved(
        prpl_opt::OptKind::BoundsCheckElision,
        "<unboxed>",
        format!("range:{var}:0..len({arr})"),
        prpl_opt::OptEvidence::Proved,
        format!("unboxed induction `{var}` in `0..len({arr})` with immutable `{arr}`"),
    ) {
        return (ctx.pco_bounds.remove(var), None);
    }
    let prev_pco = ctx.pco_bounds.insert(var.to_owned(), arr.to_owned());
    let hoisted = if !ctx.restrict_vecs.contains(arr) && !super::lists::body_writes_index(body, arr)
    {
        match env.get(arr) {
            Some(super::UTy::IntList) => {
                let _ = writeln!(out, "{pad}{{");
                let _ = writeln!(
                    out,
                    "{pad}    prpl_uv_{arr} = prpl_uvec_i64_ensure_wide(prpl_uv_{arr});"
                );
                let _ = writeln!(
                    out,
                    "{pad}    const int64_t * restrict prpl_ud_{arr} = prpl_uv_{arr}.data;"
                );
                ctx.restrict_vecs.insert(arr.to_owned());
                Some(arr.to_owned())
            }
            Some(super::UTy::FloatList) => {
                let _ = writeln!(out, "{pad}{{");
                let _ = writeln!(
                    out,
                    "{pad}    const double * restrict prpl_ud_{arr} = prpl_uv_{arr}.data;"
                );
                ctx.restrict_vecs.insert(arr.to_owned());
                Some(arr.to_owned())
            }
            _ => None,
        }
    } else {
        None
    };
    (prev_pco, hoisted)
}

/// Restore range bounds, PCO bounds, and hoisted pointer scope after a `ForRange` loop.
pub(super) fn leave_pco_range(
    ctx: &mut super::UEmitCtx<'_>,
    out: &mut String,
    pad: &str,
    var: &str,
    (prev_b, prev_sym, prev_pco): (Option<(i64, i64)>, Option<String>, Option<String>),
    hoisted_ptr: Option<String>,
) {
    use std::fmt::Write as _;
    if let Some(pb) = prev_b {
        ctx.var_bounds.insert(var.to_owned(), pb);
    } else {
        ctx.var_bounds.remove(var);
    }
    if let Some(ps) = prev_sym {
        ctx.sym_loop_vars.insert(var.to_owned(), ps);
    } else {
        ctx.sym_loop_vars.remove(var);
    }
    if let Some(pp) = prev_pco {
        ctx.pco_bounds.insert(var.to_owned(), pp);
    } else {
        ctx.pco_bounds.remove(var);
    }
    if let Some(arr) = hoisted_ptr {
        ctx.restrict_vecs.remove(&arr);
        let _ = writeln!(out, "{pad}}}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_types::Ty;

    fn int_var(n: &str) -> PirExpr {
        PirExpr::Var(n.to_owned(), Ty::Int)
    }

    fn bin(op: BinOp, l: PirExpr, r: PirExpr) -> PirExpr {
        PirExpr::Binary {
            op,
            left: Box::new(l),
            right: Box::new(r),
            ty: Ty::Int,
            line: 1,
        }
    }

    fn mcall(recv: &str, method: &str, args: Vec<PirExpr>) -> PirExpr {
        PirExpr::MethodCall {
            receiver: Box::new(int_var(recv)),
            method: method.to_owned(),
            args,
            ret_ty: Ty::Int,
            line: 1,
        }
    }

    #[test]
    fn fill_const_len_extracts_positive_constant_only() {
        let mk = |callee: &str, args: Vec<PirExpr>| PirExpr::Call {
            callee: callee.to_owned(),
            args,
            ret_ty: Ty::Int,
            line: 1,
        };
        assert_eq!(
            fill_const_len(&mk("fill", vec![PirExpr::Int(64), PirExpr::Int(0)])),
            Some(64)
        );
        assert_eq!(
            fill_const_len(&mk("fill", vec![PirExpr::Int(0), PirExpr::Int(0)])),
            None
        );
        assert_eq!(
            fill_const_len(&mk("fill", vec![PirExpr::Int(-4), PirExpr::Int(0)])),
            None
        );
        assert_eq!(fill_const_len(&mk("fill", vec![PirExpr::Int(8)])), None);
        assert_eq!(
            fill_const_len(&mk("other", vec![PirExpr::Int(8), PirExpr::Int(0)])),
            None
        );
        assert_eq!(fill_const_len(&PirExpr::Int(8)), None);
    }

    #[test]
    fn shift_and_bitwise_proofs_require_exactly_two_operands() {
        let bounds = BTreeMap::new();
        for method in ["and", "shl", "shr", "or", "wrap_add"] {
            for len in [0, 1, 3] {
                let call = mcall("bits", method, vec![PirExpr::Int(1); len]);
                assert_eq!(expr_bounds(&call, &bounds), None);
            }
            let valid = mcall("bits", method, vec![PirExpr::Int(1); 2]);
            assert!(expr_bounds(&valid, &bounds).is_some());
        }
    }

    #[test]
    fn expr_bounds_tracks_arithmetic_and_div() {
        let mut b = BTreeMap::new();
        b.insert("i".to_owned(), (0, 15));
        b.insert("j".to_owned(), (2, 7));
        b.insert("neg".to_owned(), (-5, 5));

        assert_eq!(expr_bounds(&PirExpr::Int(9), &b), Some((9, 9)));
        assert_eq!(expr_bounds(&int_var("i"), &b), Some((0, 15)));
        assert_eq!(expr_bounds(&int_var("missing"), &b), None);

        assert_eq!(
            expr_bounds(&bin(BinOp::Add, int_var("i"), int_var("j")), &b),
            Some((2, 22))
        );
        assert_eq!(
            expr_bounds(&bin(BinOp::Sub, int_var("i"), int_var("j")), &b),
            Some((-7, 13))
        );
        assert_eq!(
            expr_bounds(&bin(BinOp::Rem, int_var("i"), PirExpr::Int(8)), &b),
            Some((0, 7))
        );
        assert_eq!(
            expr_bounds(&bin(BinOp::Rem, int_var("neg"), PirExpr::Int(8)), &b),
            None
        );
        assert_eq!(
            expr_bounds(&bin(BinOp::Rem, int_var("i"), PirExpr::Int(0)), &b),
            None
        );
        assert_eq!(
            expr_bounds(&bin(BinOp::Mul, int_var("i"), int_var("j")), &b),
            None
        );

        let div_call = |a: PirExpr, c: PirExpr| PirExpr::Call {
            callee: "div".to_owned(),
            args: vec![a, c],
            ret_ty: Ty::Int,
            line: 1,
        };
        assert_eq!(
            expr_bounds(&div_call(int_var("i"), PirExpr::Int(4)), &b),
            Some((0, 3))
        );
        b.insert("offset".into(), (13, 22));
        assert_eq!(
            expr_bounds(&div_call(int_var("offset"), PirExpr::Int(4)), &b),
            Some((3, 5))
        );
        assert_eq!(
            expr_bounds(&div_call(int_var("neg"), PirExpr::Int(4)), &b),
            None
        );
        assert_eq!(
            expr_bounds(&div_call(int_var("i"), PirExpr::Int(0)), &b),
            None
        );
    }

    #[test]
    fn bit_bounds_cover_interior_values_and_reject_overflow() {
        let b = BTreeMap::from([("i".to_owned(), (0, 2)), ("j".to_owned(), (0, 2))]);
        let or = mcall("bits", "or", vec![int_var("i"), int_var("j")]);
        assert_eq!(expr_bounds(&or, &b), Some((0, 3)));
        let shl = mcall("bits", "shl", vec![PirExpr::Int(4), PirExpr::Int(62)]);
        assert_eq!(expr_bounds(&shl, &b), None);
    }

    #[test]
    fn expr_bounds_tracks_bits() {
        let mut b = BTreeMap::new();
        b.insert("i".to_owned(), (0, 15));
        b.insert("j".to_owned(), (2, 7));
        b.insert("neg".to_owned(), (-5, 5));

        let cases = [
            (
                mcall("bits", "and", vec![int_var("neg"), PirExpr::Int(255)]),
                Some((0, 255)),
            ),
            (
                mcall("bits", "and", vec![PirExpr::Int(15), int_var("neg")]),
                Some((0, 15)),
            ),
            (
                mcall("bits", "and", vec![int_var("i"), PirExpr::Int(-1)]),
                None,
            ),
            (
                mcall("bits", "shr", vec![int_var("i"), PirExpr::Int(2)]),
                Some((0, 3)),
            ),
            (
                mcall("bits", "shr", vec![int_var("j"), PirExpr::Int(1)]),
                Some((1, 3)),
            ),
            (
                mcall("bits", "shr", vec![int_var("neg"), PirExpr::Int(60)]),
                Some((0, 15)),
            ),
            (
                mcall("bits", "shr", vec![int_var("i"), PirExpr::Int(0)]),
                None,
            ),
            (
                mcall("bits", "shr", vec![int_var("i"), PirExpr::Int(64)]),
                None,
            ),
            (
                mcall("bits", "shl", vec![int_var("j"), PirExpr::Int(2)]),
                Some((8, 28)),
            ),
            (
                mcall("bits", "shl", vec![int_var("neg"), PirExpr::Int(2)]),
                None,
            ),
            (
                mcall("bits", "shl", vec![int_var("j"), PirExpr::Int(63)]),
                None,
            ),
            (
                mcall("bits", "or", vec![int_var("i"), int_var("j")]),
                Some((0, 15)),
            ),
            (
                mcall("bits", "wrap_add", vec![int_var("i"), int_var("j")]),
                Some((2, 22)),
            ),
            (
                mcall("bits", "or", vec![int_var("neg"), int_var("j")]),
                None,
            ),
            (
                mcall("other", "and", vec![int_var("i"), PirExpr::Int(7)]),
                None,
            ),
        ];
        for (expr, expected) in cases {
            assert_eq!(expr_bounds(&expr, &b), expected);
        }
    }

    #[test]
    fn index_in_bounds_and_collect_mutated_vars_work_precisely() {
        let mut lens = BTreeMap::new();
        lens.insert("xs".to_owned(), 16);
        let mut b = BTreeMap::new();
        b.insert("i".to_owned(), (0, 15));
        b.insert("oob".to_owned(), (0, 16));
        b.insert("neg".to_owned(), (-1, 5));

        assert!(index_in_bounds(&int_var("xs"), &int_var("i"), &lens, &b));
        assert!(!index_in_bounds(&int_var("xs"), &int_var("oob"), &lens, &b));
        assert!(!index_in_bounds(&int_var("xs"), &int_var("neg"), &lens, &b));
        assert!(!index_in_bounds(&int_var("ys"), &int_var("i"), &lens, &b));
        assert!(!index_in_bounds(&PirExpr::Int(0), &int_var("i"), &lens, &b));

        let stmts = vec![PirStmt::If {
            cond: PirExpr::Bool(true),
            then_body: vec![PirStmt::Assign {
                name: "a".to_owned(),
                op: prpl_syntax::ast::AssignOp::Set,
                value: PirExpr::Int(1),
                ty: Ty::Int,
                line: 1,
            }],
            else_body: vec![PirStmt::While {
                cond: PirExpr::Bool(false),
                body: vec![PirStmt::Assign {
                    name: "b".to_owned(),
                    op: prpl_syntax::ast::AssignOp::Set,
                    value: PirExpr::Int(2),
                    ty: Ty::Int,
                    line: 2,
                }],
            }],
        }];
        let mut mutated = BTreeSet::new();
        collect_mutated_vars(&stmts, &mut mutated);
        assert!(mutated.contains("a"));
        assert!(mutated.contains("b"));
    }
}

#[cfg(test)]
mod bounds_witness;
