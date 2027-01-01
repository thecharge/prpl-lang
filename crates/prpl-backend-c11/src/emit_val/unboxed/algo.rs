//! Unboxed C11 lowering for `std/text`, `std/bits`, `std/sort`, and `std/search` methods.
use super::consts::ModuleConst;
use super::{UEmitCtx, UTy, UnboxedSig, check_expr};
use prpl_pir::PirExpr;
use std::collections::BTreeMap;

fn check_scalar_method(
    mod_name: &str,
    method: &str,
    arg_tys: &[UTy],
    allocs: &mut bool,
) -> Option<UTy> {
    match (mod_name, method) {
        ("text", "byte_len") if arg_tys == [UTy::Text] => Some(UTy::Int),
        ("text", "byte_at") if arg_tys == [UTy::Text, UTy::Int] => Some(UTy::Int),
        ("text", "slice") if arg_tys == [UTy::Text, UTy::Int, UTy::Int] => {
            *allocs = true;
            Some(UTy::Text)
        }
        ("bits", "and" | "or" | "xor" | "shl" | "shr" | "wrap_add" | "wrap_sub" | "wrap_mul")
            if arg_tys == [UTy::Int, UTy::Int] =>
        {
            Some(UTy::Int)
        }
        ("bits", "not" | "clz" | "ctz" | "popcount") if arg_tys == [UTy::Int] => Some(UTy::Int),
        ("math", "log" | "exp") if matches!(arg_tys, [UTy::Float | UTy::Int]) => Some(UTy::Float),
        _ => None,
    }
}

pub(super) fn check_method_call(
    receiver: &PirExpr,
    method: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    let PirExpr::Var(mod_name, _) = receiver else {
        return None;
    };
    let mut arg_tys = Vec::with_capacity(args.len());
    for a in args {
        arg_tys.push(check_expr(a, env, sigs, consts, allocs)?);
    }
    match mod_name.as_str() {
        "sort" | "search" => check_algo_method(mod_name.as_str(), method, &arg_tys, allocs),
        _ => check_scalar_method(mod_name.as_str(), method, &arg_tys, allocs),
    }
}

fn check_algo_method(
    mod_name: &str,
    method: &str,
    arg_tys: &[UTy],
    allocs: &mut bool,
) -> Option<UTy> {
    match (mod_name, method) {
        ("sort", "radix" | "radix_parallel" | "unstable" | "stable" | "argsort")
        | ("search", "eytzinger_build" | "btree_build")
            if arg_tys == [UTy::IntList] =>
        {
            *allocs = true;
            Some(UTy::IntList)
        }
        ("sort", "radix" | "radix_parallel") if arg_tys == [UTy::FloatList] => {
            *allocs = true;
            Some(UTy::FloatList)
        }
        ("search", "binary" | "lower_bound" | "upper_bound" | "interp")
            if arg_tys == [UTy::FloatList, UTy::Float] =>
        {
            Some(UTy::Int)
        }
        ("sort", "nth")
        | ("search", "binary" | "lower_bound" | "upper_bound" | "interp" | "eytzinger" | "btree")
            if arg_tys == [UTy::IntList, UTy::Int] =>
        {
            Some(UTy::Int)
        }
        ("sort", "topk") if arg_tys == [UTy::IntList, UTy::Int] => {
            *allocs = true;
            Some(UTy::IntList)
        }
        ("sort", "is_sorted") if matches!(arg_tys, [UTy::IntList | UTy::FloatList]) => {
            Some(UTy::Bool)
        }
        _ => None,
    }
}

pub(super) fn emit_method_expr(
    ctx: &mut UEmitCtx<'_>,
    receiver: &PirExpr,
    method: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
) -> (String, UTy) {
    let PirExpr::Var(mod_name, _) = receiver else {
        return ("INT64_C(0)".to_owned(), UTy::Int);
    };
    let cargs: Vec<(String, UTy)> = args.iter().map(|a| ctx.emit_expr(a, env)).collect();
    match mod_name.as_str() {
        "sort" => emit_sort_method(method, &cargs),
        "search" => emit_search_method(method, &cargs),
        "text" => emit_text_method(method, &cargs),
        "bits" => (emit_bits_method(method, &cargs), UTy::Int),
        "math" => emit_math_method(method, &cargs),
        _ => ("INT64_C(0)".to_owned(), UTy::Int),
    }
}

fn emit_text_method(method: &str, cargs: &[(String, UTy)]) -> (String, UTy) {
    match method {
        "byte_len" => (format!("({}).len", cargs[0].0), UTy::Int),
        "byte_at" => (
            format!("prpl_utext_byte_at({}, {})", cargs[0].0, cargs[1].0),
            UTy::Int,
        ),
        "slice" => (
            format!(
                "prpl_utext_slice({}, {}, {})",
                cargs[0].0, cargs[1].0, cargs[2].0
            ),
            UTy::Text,
        ),
        _ => ("INT64_C(0)".to_owned(), UTy::Int),
    }
}

fn emit_bits_method(method: &str, cargs: &[(String, UTy)]) -> String {
    match method {
        "and" => format!(
            "((int64_t)((uint64_t)({}) & (uint64_t)({})))",
            cargs[0].0, cargs[1].0
        ),
        "or" => format!(
            "((int64_t)((uint64_t)({}) | (uint64_t)({})))",
            cargs[0].0, cargs[1].0
        ),
        "xor" => format!(
            "((int64_t)((uint64_t)({}) ^ (uint64_t)({})))",
            cargs[0].0, cargs[1].0
        ),
        "not" => format!("((int64_t)(~(uint64_t)({})))", cargs[0].0),
        "clz" => format!("prpl_ubits_clz((uint64_t)({}))", cargs[0].0),
        "ctz" => format!("prpl_ubits_ctz((uint64_t)({}))", cargs[0].0),
        "popcount" => format!("prpl_ubits_popcount((uint64_t)({}))", cargs[0].0),
        "shl" => format!(
            "((int64_t)((uint64_t)({}) << ((uint64_t)({}) & 63u)))",
            cargs[0].0, cargs[1].0
        ),
        "shr" => format!(
            "((int64_t)((uint64_t)({}) >> ((uint64_t)({}) & 63u)))",
            cargs[0].0, cargs[1].0
        ),
        "wrap_add" => format!(
            "((int64_t)((uint64_t)({}) + (uint64_t)({})))",
            cargs[0].0, cargs[1].0
        ),
        "wrap_sub" => format!(
            "((int64_t)((uint64_t)({}) - (uint64_t)({})))",
            cargs[0].0, cargs[1].0
        ),
        "wrap_mul" => format!(
            "((int64_t)((uint64_t)({}) * (uint64_t)({})))",
            cargs[0].0, cargs[1].0
        ),
        _ => "INT64_C(0)".to_owned(),
    }
}

fn emit_math_method(method: &str, cargs: &[(String, UTy)]) -> (String, UTy) {
    match method {
        "log" => (
            format!("prpl_ufn_log((double)({}))", cargs[0].0),
            UTy::Float,
        ),
        "exp" => (
            format!("prpl_ufn_exp((double)({}))", cargs[0].0),
            UTy::Float,
        ),
        _ => ("0.0".to_owned(), UTy::Float),
    }
}

pub(super) fn check_extremum_call(
    callee: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    if !matches!(callee, "max" | "min") {
        return None;
    }
    let [PirExpr::List { items, .. }] = args else {
        return None;
    };
    let [(false, a), (false, b)] = items.as_slice() else {
        return None;
    };
    let ta = check_expr(a, env, sigs, consts, allocs)?;
    let tb = check_expr(b, env, sigs, consts, allocs)?;
    match (ta, tb) {
        (UTy::Int, UTy::Int) => Some(UTy::Int),
        (UTy::Float, UTy::Float) => Some(UTy::Float),
        _ => None,
    }
}

pub(super) fn emit_extremum_call(
    ctx: &mut UEmitCtx<'_>,
    callee: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
) -> Option<(String, UTy)> {
    if !matches!(callee, "max" | "min") {
        return None;
    }
    let [PirExpr::List { items, .. }] = args else {
        return None;
    };
    let [(false, a), (false, b)] = items.as_slice() else {
        return None;
    };
    let (ac, at) = ctx.emit_expr(a, env);
    let (bc, _) = ctx.emit_expr(b, env);
    let func = match (callee, at) {
        ("max", UTy::Int) => "prpl_umax_i64",
        ("max", UTy::Float) => "prpl_umax_f64",
        ("min", UTy::Int) => "prpl_umin_i64",
        ("min", UTy::Float) => "prpl_umin_f64",
        _ => return None,
    };
    Some((format!("{func}({ac}, {bc})"), at))
}

fn emit_sort_method(method: &str, cargs: &[(String, UTy)]) -> (String, UTy) {
    match method {
        "radix" | "radix_parallel" if cargs[0].1 == UTy::FloatList => (
            format!("prpl_usort_radix_f64({})", cargs[0].0),
            UTy::FloatList,
        ),
        "radix" => (
            format!("prpl_usort_radix_i64({})", cargs[0].0),
            UTy::IntList,
        ),
        "radix_parallel" => (
            format!("prpl_usort_radix_parallel_i64({})", cargs[0].0),
            UTy::IntList,
        ),
        "unstable" => (
            format!("prpl_usort_unstable_i64({})", cargs[0].0),
            UTy::IntList,
        ),
        "stable" => (
            format!("prpl_usort_stable_i64({})", cargs[0].0),
            UTy::IntList,
        ),
        "argsort" => (
            format!("prpl_usort_argsort_i64({})", cargs[0].0),
            UTy::IntList,
        ),
        "nth" => (
            format!("prpl_usort_nth_i64({}, {}, 0)", cargs[0].0, cargs[1].0),
            UTy::Int,
        ),
        "topk" => (
            format!("prpl_usort_topk_i64({}, {}, 0)", cargs[0].0, cargs[1].0),
            UTy::IntList,
        ),
        "is_sorted" if cargs[0].1 == UTy::FloatList => (
            format!("prpl_usort_is_sorted_f64({})", cargs[0].0),
            UTy::Bool,
        ),
        "is_sorted" => (
            format!("prpl_usort_is_sorted_i64({})", cargs[0].0),
            UTy::Bool,
        ),
        _ => ("INT64_C(0)".to_owned(), UTy::Int),
    }
}

fn emit_search_method(method: &str, cargs: &[(String, UTy)]) -> (String, UTy) {
    match method {
        "binary" | "lower_bound" | "upper_bound" | "interp" => {
            let suffix = if cargs[0].1 == UTy::FloatList {
                "f64"
            } else {
                "i64"
            };
            (
                format!(
                    "prpl_usearch_{method}_{suffix}({}, {})",
                    cargs[0].0, cargs[1].0
                ),
                UTy::Int,
            )
        }
        "eytzinger_build" => (
            format!("prpl_usearch_eytzinger_build_i64({})", cargs[0].0),
            UTy::IntList,
        ),
        "eytzinger" => (
            format!("prpl_usearch_eytzinger_i64({}, {})", cargs[0].0, cargs[1].0),
            UTy::Int,
        ),
        "btree_build" => (
            format!("prpl_usearch_btree_build_i64({})", cargs[0].0),
            UTy::IntList,
        ),
        "btree" => (
            format!("prpl_usearch_btree_i64({}, {})", cargs[0].0, cargs[1].0),
            UTy::Int,
        ),
        _ => ("INT64_C(0)".to_owned(), UTy::Int),
    }
}

pub(super) fn emit_unboxed_call(
    ctx: &mut UEmitCtx<'_>,
    callee: &str,
    args: &[PirExpr],
    env: &BTreeMap<String, UTy>,
    line: usize,
) -> (String, UTy) {
    if let Some(res) = emit_extremum_call(ctx, callee, args, env) {
        return res;
    }
    let cargs: Vec<(String, UTy)> = args.iter().map(|a| ctx.emit_expr(a, env)).collect();
    if let Some(res) = emit_builtin_call(callee, args, &cargs, &ctx.var_bounds, line) {
        return res;
    }
    let sig = ctx.sigs.get(callee);
    let ret = sig.map_or(UTy::Int, |s| s.ret);
    let joined = cargs
        .into_iter()
        .enumerate()
        .map(|(i, (c, _))| {
            if sig.is_some_and(|s| s.is_mut_scalar(i)) {
                format!("&{c}")
            } else {
                c
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    (format!("prpl_ufn_{callee}({joined})"), ret)
}

pub(super) fn emit_builtin_call(
    callee: &str,
    args: &[PirExpr],
    cargs: &[(String, UTy)],
    var_bounds: &BTreeMap<String, (i64, i64)>,
    line: usize,
) -> Option<(String, UTy)> {
    Some(match callee {
        "len" if cargs[0].1 == UTy::Text => (
            format!("((int64_t)prpl_utf8_len(({}).ptr))", cargs[0].0),
            UTy::Int,
        ),
        "len" => (format!("({}).len", cargs[0].0), UTy::Int),
        "div" => emit_div_call(args, cargs, var_bounds, line),
        "int" => (format!("((int64_t)({}))", cargs[0].0), UTy::Int),
        "float" => (format!("((double)({}))", cargs[0].0), UTy::Float),
        "sqrt" => (format!("sqrt((double)({}))", cargs[0].0), UTy::Float),
        "abs" if cargs[0].1 == UTy::Float => (format!("fabs({})", cargs[0].0), UTy::Float),
        "abs" => (format!("llabs({})", cargs[0].0), UTy::Int),
        "fill" if cargs[1].1 == UTy::Float => (
            format!("prpl_uvec_f64_fill({}, {})", cargs[0].0, cargs[1].0),
            UTy::FloatList,
        ),
        "fill" => (
            format!("prpl_uvec_i64_fill({}, {})", cargs[0].0, cargs[1].0),
            UTy::IntList,
        ),
        "now_ns" => ("pv_monotonic_now_ns()".to_owned(), UTy::Int),
        _ => return None,
    })
}

fn emit_div_call(
    args: &[PirExpr],
    cargs: &[(String, UTy)],
    var_bounds: &BTreeMap<String, (i64, i64)>,
    line: usize,
) -> (String, UTy) {
    if let PirExpr::Int(c) = args[1]
        && c > 0
        && super::bounds::expr_bounds(&args[0], var_bounds).is_some_and(|(lo, _)| lo >= 0)
    {
        return (
            format!("((int64_t)((uint64_t)({}) / UINT64_C({c})))", cargs[0].0),
            UTy::Int,
        );
    }
    (
        format!("prpl_div_i64({}, {}, {line})", cargs[0].0, cargs[1].0),
        UTy::Int,
    )
}

pub(super) fn unbox_argument(ty: UTy, arg_c: &str) -> String {
    match ty {
        UTy::Int => format!("pv_unbox_i64({arg_c})"),
        UTy::Float => format!("pv_unbox_f64({arg_c})"),
        UTy::Bool => format!("pv_unbox_bool({arg_c})"),
        UTy::Text => format!("pv_unbox_text({arg_c})"),
        UTy::IntList => format!("prpl_uvec_i64_from_pv({arg_c})"),
        UTy::FloatList => format!("prpl_uvec_f64_from_pv({arg_c})"),
        UTy::BoolList => format!("prpl_uvec_bool_from_pv({arg_c})"),
        UTy::TextList => format!("prpl_uvec_text_from_pv({arg_c})"),
        UTy::Void => "0".to_owned(),
    }
}

fn emit_field_len(
    base: &str,
    env: &BTreeMap<String, UTy>,
    consts: &BTreeMap<String, ModuleConst>,
) -> (String, UTy) {
    if let Some(&ty) = env.get(base) {
        return super::lists::emit_len_code(&format!("prpl_uv_{base}"), ty);
    }
    if let Some(mc) = consts.get(base) {
        if let Some(len) = mc.table_len() {
            return (crate::emit_val_ext::integer_literal(len), UTy::Int);
        }
        let (code, ty) = mc.emit_value(base);
        return super::lists::emit_len_code(&code, ty);
    }
    super::lists::emit_len_code(&format!("prpl_uv_{base}"), UTy::IntList)
}

pub(super) fn emit_leaf_expr(
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    consts: &BTreeMap<String, ModuleConst>,
) -> Option<(String, UTy)> {
    match expr {
        PirExpr::Int(n) => Some((crate::emit_val_ext::integer_literal(*n), UTy::Int)),
        PirExpr::Float(f) => Some((format!("{f:?}"), UTy::Float)),
        PirExpr::Bool(b) => Some((b.to_string(), UTy::Bool)),
        PirExpr::ListLen(name) => {
            if !env.contains_key(name)
                && let Some(len) = consts.get(name).and_then(ModuleConst::table_len)
            {
                Some((crate::emit_val_ext::integer_literal(len), UTy::Int))
            } else {
                Some((format!("prpl_uv_{name}.len"), UTy::Int))
            }
        }
        PirExpr::Text(s) => Some((
            format!(
                "((prpl_utext_t){{\"{}\", {}}})",
                crate::escape_c_str(s),
                s.len()
            ),
            UTy::Text,
        )),
        PirExpr::Var(name, _) => {
            if let Some(&ty) = env.get(name) {
                Some((format!("prpl_uv_{name}"), ty))
            } else if let Some(mc) = consts.get(name) {
                Some(mc.emit_value(name))
            } else {
                Some((format!("prpl_uv_{name}"), UTy::Int))
            }
        }
        PirExpr::Field { base, field, .. } if field == "len" => {
            Some(emit_field_len(base, env, consts))
        }
        _ => None,
    }
}

/// Match a `for _ in 0..end { yield <const> }` comprehension lowering to a fill.
pub(super) fn match_const_for_yield(expr: &PirExpr) -> Option<(&PirExpr, &PirExpr)> {
    let PirExpr::ForExpr(inner, _) = expr else {
        return None;
    };
    let prpl_pir::PirStmt::ForRange {
        start: PirExpr::Int(0),
        end,
        inclusive: false,
        body,
        ..
    } = inner.as_ref()
    else {
        return None;
    };
    let [prpl_pir::PirStmt::Yield(val)] = body.as_slice() else {
        return None;
    };
    matches!(val, PirExpr::Int(_) | PirExpr::Float(_)).then_some((end, val))
}

pub(super) fn check_for_yield(
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
    sigs: &BTreeMap<String, UnboxedSig>,
    consts: &BTreeMap<String, ModuleConst>,
    allocs: &mut bool,
) -> Option<UTy> {
    let (end, val) = match_const_for_yield(expr)?;
    if check_expr(end, env, sigs, consts, allocs) != Some(UTy::Int) {
        return None;
    }
    *allocs = true;
    match val {
        PirExpr::Int(_) => Some(UTy::IntList),
        PirExpr::Float(_) => Some(UTy::FloatList),
        _ => None,
    }
}

pub(super) fn emit_for_yield(
    ctx: &mut UEmitCtx<'_>,
    expr: &PirExpr,
    env: &BTreeMap<String, UTy>,
) -> (String, UTy) {
    let Some((end, val)) = match_const_for_yield(expr) else {
        return ("INT64_C(0)".to_owned(), UTy::Int);
    };
    let (ec, _) = ctx.emit_expr(end, env);
    let (vc, vt) = ctx.emit_expr(val, env);
    match vt {
        UTy::Float => (format!("prpl_uvec_f64_fill({ec}, {vc})"), UTy::FloatList),
        _ => (format!("prpl_uvec_i64_fill({ec}, {vc})"), UTy::IntList),
    }
}
