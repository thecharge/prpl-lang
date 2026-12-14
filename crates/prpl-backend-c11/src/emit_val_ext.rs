//! Extended strict ISO C11 value emitter helpers (`Task 6.9`):
//! `as` JSON/limit/`check` runtime validation, overloaded function dispatch,
//! `gpu.run` kernel execution, and `std/*` module call lowering.

use crate::emit_val::ValEmitter;
use crate::escape_c_str;
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirFn, PirTypeCheck};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Convert a PIR function name (possibly containing `$overloadN`) to a strict ISO C11 identifier.
pub(crate) fn c_fn_ident(name: &str) -> String {
    name.replace("$overload", "__ov").replace('$', "__")
}

/// Emit `expr as T` with JSON parsing, field/value limit checks, and `check(...)` predicates.
pub(crate) fn emit_as_validate(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    inner: &PirExpr,
    target_name: &str,
    type_args: &[String],
    limits: Option<&(Option<f64>, Option<f64>, Option<String>)>,
) -> String {
    let iv = em.emit_expr(out, inner, pad);
    if let Some(tc) = em.module.type_checks.get(target_name).cloned() {
        return emit_type_check_as(em, out, pad, &iv, &tc, type_args, target_name);
    }
    if target_name.ends_with("[]") {
        return schema_call(em, &iv, target_name);
    }
    let res = em.fresh("asv");
    let _ = writeln!(
        out,
        "{pad}prpl_val_t {res} = pv_as_cast({iv}, \"{}\");",
        escape_c_str(target_name)
    );
    if let Some((lo, hi, msg)) = limits {
        emit_limits_check_stmt(out, pad, &res, *lo, *hi, msg.as_deref(), "");
    }
    res
}

fn schema_call(em: &mut ValEmitter<'_>, value: &str, ty: &str) -> String {
    if !ty.ends_with("[]") && !ty.ends_with('?') && !em.module.type_checks.contains_key(ty) {
        return format!("pv_as_cast({value}, \"{}\")", escape_c_str(ty));
    }
    let next = em.schema_functions.len();
    let function = em
        .schema_functions
        .entry(ty.to_owned())
        .or_insert_with(|| format!("prpl_validate_{next}"));
    format!("{function}({value})")
}

pub(crate) fn emit_nested_schemas(em: &mut ValEmitter<'_>) -> (String, String) {
    let mut declarations = String::new();
    let mut bodies = String::new();
    let mut done = std::collections::BTreeSet::new();
    while let Some((ty, function)) = em
        .schema_functions
        .iter()
        .find(|(ty, _)| !done.contains(*ty))
        .map(|(ty, function)| (ty.clone(), function.clone()))
    {
        done.insert(ty.clone());
        let _ = writeln!(
            declarations,
            "static prpl_val_t {function}(prpl_val_t value);"
        );
        let _ = writeln!(bodies, "static prpl_val_t {function}(prpl_val_t value) {{");
        let result = if let Some(inner) = ty.strip_suffix('?') {
            let nested = schema_call(em, "value", inner);
            format!("value.tag == PV_NULL ? value : {nested}")
        } else if let Some(elem) = ty.strip_suffix("[]") {
            emit_checked_list(em, &mut bodies, elem)
        } else {
            let tc = em.module.type_checks[&ty].clone();
            emit_type_check_as(em, &mut bodies, "    ", "value", &tc, &[], &ty)
        };
        let _ = writeln!(
            bodies,
            "    return {result};
}}"
        );
    }
    (declarations, bodies)
}

fn emit_checked_list(em: &mut ValEmitter<'_>, out: &mut String, elem: &str) -> String {
    let pad = "    ";
    let res = em.fresh("asv");
    let index = em.fresh("idx");
    let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_parse_json(value);");
    let _ = writeln!(
        out,
        "{pad}if ({res}.tag != PV_LIST && {res}.tag != PV_ERR) {res} = pv_err(\"ValidationError\", \"expected list\");"
    );
    let _ = writeln!(out, "{pad}if ({res}.tag == PV_LIST) {{");
    let input = em.fresh("rows");
    let _ = writeln!(out, "{pad}    prpl_vlist_t *{input} = {res}.as.list;");
    let _ = writeln!(out, "{pad}    {res} = pv_list_new();");
    let _ = writeln!(
        out,
        "{pad}    for (int64_t {index}=0; {index} < {input}->len; ++{index}) {{"
    );
    let item = format!("{input}->items[{index}]");
    let checked = schema_call(em, &item, elem);
    let _ = writeln!(out, "{pad}        prpl_val_t item = {checked};");
    let _ = writeln!(
        out,
        "{pad}        if (item.tag == PV_ERR) {{ {res} = pv_index_error(item, {index}); break; }}"
    );
    let _ = writeln!(
        out,
        "{pad}        pv_list_push_mut({res}.as.list, item);
{pad}    }}
{pad}}}"
    );
    res
}

fn emit_type_check_as(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    iv: &str,
    tc: &PirTypeCheck,
    type_args: &[String],
    target_name: &str,
) -> String {
    let res = em.fresh("tcv");
    if tc.base == "record" {
        emit_record_type_check(em, out, pad, iv, &res, tc, target_name);
    } else {
        if tc.alternatives.is_empty() {
            let checked = schema_call(em, iv, &tc.base);
            let _ = writeln!(out, "{pad}prpl_val_t {res} = {checked};");
        } else {
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {res} = pv_err(\"ValidationError\", \"no matching union member\");"
            );
            for member in &tc.alternatives {
                let checked = schema_call(em, iv, member);
                let _ = writeln!(
                    out,
                    "{pad}if ({res}.tag == PV_ERR) {{
{pad}    prpl_val_t candidate = {checked};
{pad}    if (candidate.tag != PV_ERR) {res} = candidate;
{pad}}}"
                );
            }
        }
        if let Some((lo, hi, ref msg)) = tc.limits {
            emit_limits_check_stmt(out, pad, &res, lo, hi, msg.as_deref(), "");
        }
    }
    if let Some((param, cond_expr, msg)) = &tc.check {
        let _ = writeln!(out, "{pad}if ({res}.tag != PV_ERR) {{");
        let ip = format!("{pad}    ");
        em.local_vars.push(std::collections::BTreeSet::new());
        let _ = writeln!(out, "{ip}prpl_val_t prpl_v_{param} = {res};");
        let _ = writeln!(out, "{ip}(void)prpl_v_{param};");
        em.declare_var(param);
        for (tp, ta) in tc.type_params.iter().zip(type_args.iter()) {
            let _ = writeln!(
                out,
                "{ip}prpl_val_t prpl_v_{tp} = pv_text(\"{}\");",
                escape_c_str(ta)
            );
            let _ = writeln!(out, "{ip}(void)prpl_v_{tp};");
            em.declare_var(tp);
        }
        let cv = em.emit_expr(out, cond_expr, &ip);
        let _ = writeln!(
            out,
            "{ip}if (!pv_truthy({cv})) {res} = pv_err(\"ValidationError\", \"{}\");",
            escape_c_str(msg)
        );
        em.local_vars.pop();
        let _ = writeln!(out, "{pad}}}");
    }
    res
}

fn emit_record_type_check(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    iv: &str,
    res: &str,
    tc: &PirTypeCheck,
    target_name: &str,
) {
    if tc.fields.is_empty() {
        let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_parse_json({iv});");
        let _ = writeln!(
            out,
            "{pad}if ({res}.tag != PV_ERR && {res}.tag != PV_REC) {res} = pv_err(\"ValidationError\", \"expected record\");"
        );
    } else {
        let jf = em.fresh("jf");
        let fnames: Vec<String> = tc
            .fields
            .iter()
            .map(|f| format!("\"{}\"", escape_c_str(&f.name)))
            .collect();
        let nf = fnames.len();
        let _ = writeln!(
            out,
            "{pad}static const char *const {jf}[{nf}] = {{ {} }};",
            fnames.join(", ")
        );
        let _ = writeln!(
            out,
            "{pad}prpl_val_t {res} = pv_json_extract_fields({iv}, {nf}, {jf});"
        );
    }
    let _ = writeln!(out, "{pad}if ({res}.tag != PV_ERR) {{");
    let ip = format!("{pad}    ");
    for f in &tc.fields {
        emit_checked_field(em, out, &ip, res, target_name, f);
    }
    let _ = writeln!(out, "{pad}}}");
}

fn emit_checked_field(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    ip: &str,
    res: &str,
    target_name: &str,
    f: &prpl_pir::PirFieldCheck,
) {
    let fv = em.fresh("fv");
    let fname = escape_c_str(&f.name);
    let _ = writeln!(out, "{ip}if ({res}.tag != PV_ERR) {{");
    let _ = writeln!(
        out,
        "{ip}    prpl_val_t {fv} = pv_rec_get_field({res}, \"{fname}\");"
    );
    let info = em
        .module
        .records
        .get(target_name)
        .and_then(|schema| schema.fields.iter().find(|field| field.name == f.name));
    let present = format!("pv_rec_has_all({res}, 1, (const char *const[]){{\"{fname}\"}})");
    let default = info.and_then(|field| {
        field
            .default_int
            .map(|n| format!("pv_int({n})"))
            .or_else(|| {
                field
                    .default_text
                    .as_ref()
                    .map(|text| format!("pv_text(\"{}\")", escape_c_str(text)))
            })
    });
    let nullable = info.is_some_and(|field| field.optional);
    if let Some(value) = default {
        let _ = writeln!(
            out,
            "{ip}    if (!{present} || pv_blank_text({fv})) {fv} = {value};"
        );
    } else if nullable {
        let _ = writeln!(out, "{ip}    if (pv_blank_text({fv})) {fv} = pv_null();");
    } else {
        let _ = writeln!(
            out,
            "{ip}    if (!{present}) {fv} = pv_err(\"ValidationError\", \"missing required field\");"
        );
    }
    let guard = if nullable {
        format!("if ({fv}.tag != PV_NULL) ")
    } else {
        String::new()
    };
    let converted = schema_call(em, &fv, &f.base);
    let _ = writeln!(out, "{ip}    {guard}{fv} = {converted};");
    if let Some((lo, hi, ref msg)) = f.limits {
        emit_limits_check_stmt(out, &format!("{ip}    "), &fv, lo, hi, msg.as_deref(), "");
    }
    let _ = writeln!(
        out,
        "{ip}    if ({fv}.tag == PV_ERR) {{ {res} = pv_prefix_error({fv}, \"{fname}\"); }} else if ({res}.tag == PV_REC && {res}.as.rec) {{ pv_rec_set_mut({res}.as.rec, \"{fname}\", {fv}); }}"
    );
    let _ = writeln!(out, "{ip}}}");
}

fn emit_limits_check_stmt(
    out: &mut String,
    pad: &str,
    var: &str,
    lo: Option<f64>,
    hi: Option<f64>,
    custom_msg: Option<&str>,
    path: &str,
) {
    let (hlo, lv) = lo.map_or(("false", 0.0), |v| ("true", v));
    let (hhi, hv) = hi.map_or(("false", 0.0), |v| ("true", v));
    let cm = escape_c_str(custom_msg.unwrap_or(""));
    let ep = escape_c_str(path);
    let _ = writeln!(
        out,
        "{pad}{var} = pv_check_val_limits({var}, {hlo}, {lv:?}, {hhi}, {hv:?}, \"{cm}\", \"{ep}\");"
    );
}

/// Emit overload dispatcher functions for any base name with 2+ overloads (e.g. `area(Circle)` / `area(Square)`).
pub(crate) fn emit_overload_dispatchers(em: &ValEmitter<'_>, out: &mut String) {
    let mut groups: BTreeMap<String, Vec<&PirFn>> = BTreeMap::new();
    for f in &em.module.functions {
        let base = f.name.split('$').next().unwrap_or(&f.name).to_owned();
        groups.entry(base).or_default().push(f);
    }
    for (base, overloads) in groups {
        if overloads.len() <= 1 {
            continue;
        }
        let _ = writeln!(
            out,
            "static prpl_val_t prpl_fn_{base}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {{"
        );
        for ov in &overloads {
            let cid = c_fn_ident(&ov.name);
            if let Some((_, Ty::Record(rname))) = ov.params.first()
                && let Some(schema) = em.module.records.get(rname)
            {
                let keys: Vec<String> = schema
                    .fields
                    .iter()
                    .map(|f| format!("\"{}\"", escape_c_str(&f.name)))
                    .collect();
                let nk = keys.len();
                let _ = writeln!(
                    out,
                    "    if (_argc >= 1) {{ const char *_ks[{nk}] = {{ {} }}; if (pv_rec_has_all(_argv[0], {nk}, _ks)) return prpl_fn_{cid}__impl(_env, _argc, _argv); }}",
                    keys.join(", ")
                );
                continue;
            }
            let _ = writeln!(out, "    return prpl_fn_{cid}__impl(_env, _argc, _argv);");
        }
        let first_id = c_fn_ident(&overloads[0].name);
        let _ = writeln!(
            out,
            "    return prpl_fn_{first_id}__impl(_env, _argc, _argv);\n}}\n"
        );
    }
}

/// Emit `gpu.run(kernel, count, ...args)` executing `kernel(i, ...args)` on the deterministic
/// CPU fallback for `i in 0..count` with `mut` buffer writeback and checked `count`.
pub(crate) fn emit_gpu_run(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    args: &[PirExpr],
) -> String {
    let Some(PirExpr::Var(kname, _)) = args.first() else {
        let _ = writeln!(
            out,
            "{pad}prpl_fault(\"E022\", \"gpu.run expects a @gpu kernel function\", 0);"
        );
        return "pv_null()".to_owned();
    };
    let Some(count_expr) = args.get(1) else {
        let _ = writeln!(
            out,
            "{pad}prpl_fault(\"F002\", \"gpu.run requires a count argument\", 0);"
        );
        return "pv_null()".to_owned();
    };
    let kcid = c_fn_ident(kname);
    let nval = em.emit_expr(out, count_expr, pad);
    let muts = em.fn_mut_params.get(kname).cloned().unwrap_or_default();
    let uses_mut = muts.iter().any(|b| *b);
    let mut rendered = Vec::new();
    for (idx, arg) in args[2..].iter().enumerate() {
        let is_m = muts.get(idx + 1).copied().unwrap_or(false);
        if is_m {
            if let PirExpr::Var(vname, _) = arg {
                rendered.push(format!("&({})", em.var_ref(vname)));
            } else {
                let av = em.emit_expr(out, arg, pad);
                let tmp = em.fresh("ga");
                let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {av};");
                rendered.push(format!("&{tmp}"));
            }
        } else {
            let av = em.emit_expr(out, arg, pad);
            let tmp = em.fresh("ga");
            let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {av};");
            rendered.push(tmp);
        }
    }
    let nv = em.fresh("gnv");
    let gi = em.fresh("gi");
    let gn = em.fresh("gn");
    let _ = writeln!(out, "{pad}prpl_val_t {nv} = {nval};");
    let _ = writeln!(
        out,
        "{pad}if ({nv}.tag != PV_INT || {nv}.as.i < 0) {{ prpl_fault(\"F002\", \"gpu.run count must be a non-negative int\", 0); }}"
    );
    let _ = writeln!(out, "{pad}int64_t {gn} = {nv}.as.i;");
    let _ = writeln!(out, "{pad}for (int64_t {gi} = 0; {gi} < {gn}; ++{gi}) {{");
    if uses_mut {
        let mut call_args = vec![format!("pv_int({gi})")];
        call_args.extend(rendered);
        let _ = writeln!(
            out,
            "{pad}    (void)prpl_fn_{kcid}({});",
            call_args.join(", ")
        );
    } else {
        let arr = em.fresh("gargv");
        let mut call_args = vec![format!("pv_int({gi})")];
        call_args.extend(rendered);
        let n = call_args.len();
        let _ = writeln!(
            out,
            "{pad}    prpl_val_t {arr}[{n}] = {{ {} }};",
            call_args.join(", ")
        );
        let _ = writeln!(out, "{pad}    (void)prpl_fn_{kcid}(NULL, {n}, {arr});");
    }
    let _ = writeln!(out, "{pad}}}");
    "pv_null()".to_owned()
}
