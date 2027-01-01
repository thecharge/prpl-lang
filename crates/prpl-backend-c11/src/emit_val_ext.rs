//! Extended strict ISO C11 value emitter helpers (`Task 6.9`):
//! `as` JSON/limit/`check` runtime validation, overloaded function dispatch,
//! `gpu.run` kernel execution, and `std/*` module call lowering.

use crate::emit_val::ValEmitter;
use crate::emit_val::record_schema;
use crate::escape_c_str;
use prpl_pir::{PirBound, PirExpr, PirFn, PirLimits, PirTypeCheck};
use prpl_types::Ty;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Convert a PIR function name (possibly containing `$overloadN`) to a strict ISO C11 identifier.
pub(crate) fn c_fn_ident(name: &str) -> String {
    name.replace("$overload", "__ov").replace('$', "__")
}

#[derive(Clone, Copy)]
struct Target<'a> {
    name: &'a str,
    member: bool,
}

/// Emit `expr as T` with JSON parsing, field/value limit checks, and `check(...)` predicates.
pub(crate) fn emit_as_validate(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    inner: &PirExpr,
    target_name: &str,
    type_args: &[String],
    limits: Option<&PirLimits>,
) -> String {
    let value = em.emit_expr(out, inner, pad);
    let iv = em.fresh("input");
    let _ = writeln!(out, "{pad}prpl_val_t {iv} = pv_validation_input({value});");
    let cast = if let Some(tc) = em.module.type_checks.get(target_name).cloned() {
        emit_type_check_as(
            em,
            out,
            pad,
            &iv,
            &tc,
            type_args,
            Target {
                name: target_name,
                member: false,
            },
        )
    } else {
        schema_call(em, &iv, target_name)
    };
    if limits.is_none() {
        return cast;
    }
    let res = em.fresh("asv");
    let _ = writeln!(out, "{pad}prpl_val_t {res} = {cast};");
    if let Some((lo, hi, msg)) = limits {
        emit_limits_check_stmt(out, pad, &res, *lo, *hi, msg.as_deref(), "");
    }
    res
}

pub(crate) fn schema_call(em: &mut ValEmitter<'_>, value: &str, ty: &str) -> String {
    schema_call_in(em, value, ty, false)
}

pub(crate) fn schema_call_in(
    em: &mut ValEmitter<'_>,
    value: &str,
    ty: &str,
    member: bool,
) -> String {
    if let Some(cast) = ValEmitter::sized_cast(value, ty, member) {
        return cast;
    }
    if !member
        && !ty.ends_with("[]")
        && !ty.ends_with('?')
        && !em.module.type_checks.contains_key(ty)
    {
        return format!("pv_as_cast({value}, \"{}\")", escape_c_str(ty));
    }
    let next = em.schema_functions.len();
    let function = em
        .schema_functions
        .entry((ty.to_owned(), member))
        .or_insert_with(|| format!("prpl_validate_{next}"));
    format!("{function}({value})")
}

pub(crate) fn emit_nested_schemas(em: &mut ValEmitter<'_>) -> (String, String) {
    let mut declarations = String::new();
    let mut bodies = String::new();
    let mut done = std::collections::BTreeSet::new();
    while let Some(((ty, member), function)) = em
        .schema_functions
        .iter()
        .find(|(ty, _)| !done.contains(*ty))
        .map(|(ty, function)| (ty.clone(), function.clone()))
    {
        done.insert((ty.clone(), member));
        let _ = writeln!(
            declarations,
            "static prpl_val_t {function}(prpl_val_t value);"
        );
        let _ = writeln!(bodies, "static prpl_val_t {function}(prpl_val_t value) {{");
        let result = if let Some(inner) = ty.strip_suffix('?') {
            let nested = schema_call_in(em, "value", inner, member);
            format!("value.tag == PV_NULL ? value : {nested}")
        } else if let Some(elem) = ty.strip_suffix("[]") {
            if member {
                bodies.push_str("    if (value.tag != PV_LIST) return pv_err(\"ValidationError\", PRPL_MSG_EXPECTED_LIST);\n");
            }
            emit_checked_list(em, &mut bodies, elem, member)
        } else if let Some(tc) = em.module.type_checks.get(&ty).cloned() {
            if member && (tc.base == "record" || tc.discriminator.is_some()) {
                bodies.push_str("    if (value.tag != PV_REC) return pv_err(\"ValidationError\", PRPL_MSG_EXPECTED_RECORD);\n");
            }
            emit_type_check_as(
                em,
                &mut bodies,
                "    ",
                "value",
                &tc,
                &[],
                Target { name: &ty, member },
            )
        } else {
            record_schema::member_primitive(&ty)
        };
        let _ = writeln!(
            bodies,
            "    return {result};
}}"
        );
    }
    (declarations, bodies)
}

fn emit_checked_list(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    elem: &str,
    member: bool,
) -> String {
    let pad = "    ";
    let res = em.fresh("asv");
    if let Some(field) = match elem {
        "float" => Some("value.as.list->numbers || value.as.list->singles"),
        "float[]" => Some("value.as.list->matrix"),
        _ => None,
    } {
        let _ = writeln!(
            out,
            "{pad}if (value.tag == PV_LIST && ({field})) return value;"
        );
    }
    let index = em.fresh("idx");
    let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_parse_json(value);");
    let _ = writeln!(
        out,
        "{pad}if ({res}.tag != PV_LIST && {res}.tag != PV_ERR) {res} = pv_err(\"ValidationError\", PRPL_MSG_EXPECTED_LIST);"
    );
    let _ = writeln!(out, "{pad}if ({res}.tag == PV_LIST) {{");
    let input = em.fresh("rows");
    let _ = writeln!(out, "{pad}    prpl_vlist_t *{input} = {res}.as.list;");
    let _ = writeln!(
        out,
        "{pad}    bool direct = {input}->wire_items;
{pad}    {input}->wire_items = false;
{pad}    if (!direct) {res} = pv_list_new();"
    );
    let _ = writeln!(
        out,
        "{pad}    for (int64_t {index}=0; {index} < {input}->len; ++{index}) {{"
    );
    let item = format!("pv_at({input}, {index})");
    let checked = schema_call_in(em, &item, elem, member);
    let _ = writeln!(out, "{pad}        prpl_val_t item = {checked};");
    let _ = writeln!(
        out,
        "{pad}        if (item.tag == PV_ERR) {{ {res} = pv_index_error(item, {index}); break; }}"
    );
    let _ = writeln!(
        out,
        "{pad}        if (direct) {input}->items[{index}] = item;
{pad}        else pv_list_push_mut({res}.as.list, item);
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
    target: Target<'_>,
) -> String {
    let res = em.fresh("tcv");
    if !tc.axes.is_empty() {
        let source = if target.member {
            iv.to_owned()
        } else {
            format!("pv_parse_json({iv})")
        };
        let _ = writeln!(out, "{pad}prpl_val_t {res} = {source};");
        let matches = crate::emit_val::array_matches(&res, &tc.axes);
        let checked = schema_call_in(em, &res, &tc.base, target.member);
        let _ = writeln!(out, "{pad}if ({res}.tag != PV_ERR) {{");
        let _ = writeln!(
            out,
            "{pad}    {res} = {matches} ? {checked} : pv_err(\"ValidationError\", PRPL_MSG_SHAPE_MISMATCH);"
        );
        let _ = writeln!(
            out,
            "{pad}    if ({res}.tag == PV_LIST) {res}.array_rank = {};",
            tc.axes.len()
        );
        let _ = writeln!(out, "{pad}}}");
    } else if let Some(contract) = &tc.index {
        record_schema::open(out, pad, iv, &res, contract);
    } else if let Some(tag) = &tc.discriminator {
        record_schema::tagged(em, out, pad, iv, &res, tag, &tc.alternatives);
    } else if let Some(literal) = &tc.literal {
        let _ = writeln!(out, "{pad}prpl_val_t {res} = {iv};");
        let _ = writeln!(
            out,
            "{pad}{res} = {};",
            record_schema::literal(&res, literal)
        );
    } else if tc.base == "record" {
        emit_record_type_check(em, out, pad, iv, &res, tc, target);
    } else {
        if tc.alternatives.is_empty() {
            let checked = schema_call_in(em, iv, &tc.base, target.member);
            let _ = writeln!(out, "{pad}prpl_val_t {res} = {checked};");
        } else {
            record_schema::union(em, out, pad, iv, &res, &tc.alternatives, target.member);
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
    target: Target<'_>,
) {
    if tc.fields.is_empty() {
        let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_parse_json({iv});");
        let _ = writeln!(
            out,
            "{pad}if ({res}.tag != PV_ERR && {res}.tag != PV_REC) {res} = pv_err(\"ValidationError\", PRPL_MSG_EXPECTED_RECORD);"
        );
    } else {
        let jf = em.fresh("jf");
        let fnames: Vec<String> = tc
            .fields
            .iter()
            .map(|f| format!("\"{}\"", escape_c_str(&f.info.name)))
            .collect();
        let nf = fnames.len();
        let mut order: Vec<_> = (0..nf).collect();
        order.sort_by_key(|&i| &tc.fields[i].info.name);
        let indices = order
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            out,
            "{pad}static const char *const {jf}[{nf}] = {{ {} }};",
            fnames.join(", ")
        );
        let _ = writeln!(
            out,
            "{pad}static const int {jf}_order[{nf}] = {{ {indices} }};\n{pad}prpl_val_t {res} = pv_schema_fields({iv}, \"{}\", {nf}, {jf}, {jf}_order);",
            escape_c_str(target.name)
        );
    }
    let _ = writeln!(out, "{pad}if ({res}.tag != PV_ERR) {{");
    let ip = format!("{pad}    ");
    for f in &tc.fields {
        emit_checked_field(em, out, &ip, res, f, target.member);
    }
    let _ = writeln!(out, "{pad}}}");
}

pub(crate) fn field_default(field: &prpl_types::FieldInfo) -> Option<String> {
    if let Some(n) = field.default_int {
        return Some(format!("pv_int({})", integer_literal(n)));
    }
    if let Some(b) = field.default_bool {
        return Some(format!("pv_bool({b})"));
    }
    if let Some(bits) = field.default_float_bits {
        return Some(format!("pv_float({:?})", f64::from_bits(bits)));
    }
    field
        .default_text
        .as_ref()
        .map(|text| format!("pv_text(\"{}\")", escape_c_str(text)))
}

fn emit_checked_field(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    ip: &str,
    res: &str,
    f: &prpl_pir::PirFieldCheck,
    member: bool,
) {
    let fv = em.fresh("fv");
    let fname = escape_c_str(&f.info.name);
    let present = format!("pv_rec_has_all({res}, 1, (const char *const[]){{\"{fname}\"}})");
    let condition = if f.exact_optional {
        format!(" && {present}")
    } else {
        String::new()
    };
    let _ = writeln!(out, "{ip}if ({res}.tag != PV_ERR{condition}) {{");
    let _ = writeln!(
        out,
        "{ip}    prpl_val_t {fv} = pv_rec_get_field({res}, \"{fname}\");"
    );
    let default = field_default(&f.info);
    let nullable = !f.exact_optional && f.info.optional;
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
            "{ip}    if (!{present}) {fv} = pv_err(\"ValidationError\", PRPL_MSG_MISSING_REQUIRED_FIELD);"
        );
    }
    let guard = if nullable {
        format!("if ({fv}.tag != PV_NULL) ")
    } else {
        String::new()
    };
    let converted = f.literal.as_ref().map_or_else(
        || schema_call_in(em, &fv, &f.base, member),
        |tag| record_schema::literal(&fv, tag),
    );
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

/// Render the shared diagnostic once while emitting the native program.
pub(crate) fn emit_range_message(
    lo: Option<PirBound>,
    hi: Option<PirBound>,
    message: Option<&str>,
) -> String {
    let label = |bound| match bound {
        PirBound::Int(n) => n.to_string(),
        PirBound::Float(n) => n.to_string(),
    };
    let default;
    let message = if let Some(custom) = message {
        custom
    } else {
        default =
            prpl_diag::range::range_message(lo.map(label).as_deref(), hi.map(label).as_deref());
        &default
    };
    format!("\"{}\"", escape_c_str(message))
}

/// Emit a tagged endpoint. Null represents an open endpoint.
pub(crate) fn emit_bound(bound: Option<PirBound>) -> String {
    match bound {
        Some(PirBound::Int(n)) => format!("pv_int({})", integer_literal(n)),
        Some(PirBound::Float(n)) => format!("pv_float({n:?})"),
        None => "pv_null()".to_owned(),
    }
}

pub(crate) fn integer_literal(n: i64) -> String {
    if n == i64::MIN {
        return "INT64_MIN".into();
    }
    format!("INT64_C({n})")
}

fn emit_limits_check_stmt(
    out: &mut String,
    pad: &str,
    var: &str,
    lo: Option<PirBound>,
    hi: Option<PirBound>,
    custom_msg: Option<&str>,
    path: &str,
) {
    let cm = emit_range_message(lo, hi, custom_msg);
    let lo = emit_bound(lo);
    let hi = emit_bound(hi);
    let ep = escape_c_str(path);
    let _ = writeln!(
        out,
        "{pad}{var} = pv_check_val_limits({var}, {lo}, {hi}, {cm}, \"{ep}\");"
    );
}

fn overload_guard(em: &ValEmitter<'_>, index: usize, ty: &Ty) -> Option<String> {
    let tag = match ty {
        Ty::Int => "PV_INT",
        Ty::Bool => "PV_BOOL",
        Ty::Float => "PV_FLOAT",
        Ty::Text => "PV_TEXT",
        Ty::List(_) => "PV_LIST",
        Ty::Record(name) => {
            let schema = em.module.records.get(name)?;
            let keys: Vec<_> = schema
                .fields
                .iter()
                .filter(|f| !f.optional && !f.has_default())
                .map(|f| format!("\"{}\"", escape_c_str(&f.name)))
                .collect();
            if !keys.is_empty() {
                return Some(format!(
                    "pv_rec_has_all(_argv[{index}], {}, (const char *[]){{ {} }})",
                    keys.len(),
                    keys.join(", ")
                ));
            }
            "PV_REC"
        }
        _ => return None,
    };
    Some(format!("_argv[{index}].tag == {tag}"))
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
        let storage = if em.shard_boxed_fns { "" } else { "static " };
        let _ = writeln!(
            out,
            "{storage}prpl_val_t prpl_fn_{base}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {{"
        );
        for ov in &overloads {
            let cid = c_fn_ident(&ov.name);
            let mut guards = vec![format!("_argc == {}", ov.params.len())];
            for (index, (_, ty)) in ov.params.iter().enumerate() {
                if let Some(test) = overload_guard(em, index, ty) {
                    guards.push(test);
                }
            }
            let condition = guards.join(" && ");
            let _ = writeln!(
                out,
                "    if ({condition}) return prpl_fn_{cid}__impl(_env, _argc, _argv);"
            );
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
    dispatch: bool,
    line: usize,
) -> String {
    if dispatch && let Some((provider, rest)) = args.split_first() {
        let value = em.emit_expr(out, provider, pad);
        let selected = em.fresh("gpu_provider");
        let _ = writeln!(
            out,
            "{pad}enum pv_gpu_backend {selected} = pv_gpu_select({value}, {line});"
        );
        return emit_gpu_loop(em, out, pad, rest, line, Some(&selected));
    }
    emit_gpu_loop(em, out, pad, args, line, None);
    "pv_null()".to_owned()
}

fn emit_gpu_loop(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    args: &[PirExpr],
    line: usize,
    selection: Option<&str>,
) -> String {
    let Some(PirExpr::Var(kname, _)) = args.first() else {
        let _ = writeln!(
            out,
            "{pad}prpl_fault(PRPL_CODE_E022, PRPL_MSG_GPU_KERNEL_EXPECTED, {line});"
        );
        return "pv_null()".to_owned();
    };
    let Some(count_expr) = args.get(1) else {
        let _ = writeln!(
            out,
            "{pad}prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_COUNT_REQUIRED, {line});"
        );
        return "pv_null()".to_owned();
    };
    let kcid = c_fn_ident(kname);
    let nval = em.emit_expr(out, count_expr, pad);
    let nv = em.fresh("gnv");
    let gi = em.fresh("gi");
    let gn = em.fresh("gn");
    let _ = writeln!(out, "{pad}prpl_val_t {nv} = {nval};");
    let _ = writeln!(
        out,
        "{pad}if ({nv}.tag != PV_INT || {nv}.as.i < 0) {{ prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_COUNT_INVALID, {line}); }}"
    );
    let _ = writeln!(out, "{pad}int64_t {gn} = {nv}.as.i;");
    let mutable = em.mut_functions.get(kname).copied();
    let muts = mutable.map_or(&[][..], |f| f.mut_params.as_slice());
    let rendered = args[2..]
        .iter()
        .enumerate()
        .map(|(idx, arg)| {
            gpu_argument(
                em,
                out,
                pad,
                arg,
                muts.get(idx + 1).copied().unwrap_or(false),
            )
        })
        .collect::<Vec<_>>();
    let result = if let Some(selected) = selection {
        let receipt = em.fresh("gpu_receipt");
        let _ = writeln!(
            out,
            "{pad}prpl_val_t {receipt} = pv_gpu_receipt({selected}, {nv});"
        );
        let (cuda, hip, vulkan) = gpu_launch(em.module, kname, &rendered, &gn, &receipt, line);
        let _ = writeln!(
            out,
            "#ifdef PRPL_HAS_CUDA_LOADER\n{pad}if ({selected} == PV_GPU_CUDA) {{\n{pad}    {cuda}\n{pad}}} else\n#endif\n#ifdef PRPL_HAS_HIP_LOADER\n{pad}if ({selected} == PV_GPU_HIP) {{\n{pad}    {hip}\n{pad}}} else\n#endif\n#ifdef PRPL_ENABLE_VULKAN\n{pad}if ({selected} == PV_GPU_VULKAN) {{\n{pad}    {vulkan}\n{pad}}} else\n#endif"
        );
        receipt
    } else {
        nv
    };
    let _ = writeln!(out, "{pad}for (int64_t {gi} = 0; {gi} < {gn}; ++{gi}) {{");
    let mut call_args = vec![format!("pv_int({gi})")];
    call_args.extend(rendered);
    if let Some(function) = mutable {
        if function.param_defaults.iter().any(Option::is_some) {
            call_args.insert(0, call_args.len().to_string());
        }
        let _ = writeln!(
            out,
            "{pad}    (void)prpl_fn_{kcid}({});",
            call_args.join(", ")
        );
    } else {
        let arr = em.fresh("gargv");
        let n = call_args.len();
        let _ = writeln!(
            out,
            "{pad}    prpl_val_t {arr}[{n}] = {{ {} }};",
            call_args.join(", ")
        );
        let _ = writeln!(out, "{pad}    (void)prpl_fn_{kcid}(NULL, {n}, {arr});");
    }
    let _ = writeln!(out, "{pad}}}");
    result
}

fn gpu_argument(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    arg: &PirExpr,
    mutable: bool,
) -> String {
    if mutable && let PirExpr::Var(name, _) = arg {
        return format!("&({})", em.var_ref(name));
    }
    let value = em.emit_expr(out, arg, pad);
    let tmp = em.fresh("ga");
    let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {value};");
    if mutable { format!("&{tmp}") } else { tmp }
}

#[cfg(not(feature = "gpu"))]
fn gpu_launch(
    _module: &prpl_pir::PirModule,
    _name: &str,
    _args: &[String],
    _count: &str,
    _receipt: &str,
    line: usize,
) -> (String, String, String) {
    let reject = format!("prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_KERNEL_EXPECTED, {line});");
    (reject.clone(), reject.clone(), reject)
}

#[cfg(feature = "gpu")]
fn gpu_launch(
    module: &prpl_pir::PirModule,
    name: &str,
    args: &[String],
    count: &str,
    receipt: &str,
    line: usize,
) -> (String, String, String) {
    use prpl_backend_gpu::{
        GpuKernelKind, Parameter, emit_hip, emit_ptx, emit_spirv_words, extract_gpu_kernels,
        hip_entry,
    };
    let reject = || format!("prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_KERNEL_EXPECTED, {line});");
    let Some(kernel) = extract_gpu_kernels(module)
        .ok()
        .and_then(|kernels| kernels.into_iter().find(|k| k.name == name))
    else {
        return (reject(), reject(), reject());
    };
    let (a, x, y, kind) = match (&kernel.kind, args) {
        (GpuKernelKind::SaxpyF32, [a, x, y]) => (
            format!("pv_gpu_float({a}, {line})"),
            x,
            y,
            "PRPL_VK_F32_SAXPY",
        ),
        (GpuKernelKind::BinaryArrayF32 { .. }, [x, y]) => {
            ("0.0f".to_owned(), x, y, "PRPL_VK_F32_BINARY")
        }
        _ => return (reject(), reject(), reject()),
    };
    let fields = kernel
        .kind
        .parameters()
        .iter()
        .map(|param| match param {
            Parameter::Count => "0",
            Parameter::Factor => "1",
            Parameter::Input => "2",
            Parameter::Output => "3",
        })
        .collect::<Vec<_>>()
        .join(", ");
    let entry = kernel.safe_entry_name();
    let width = kernel.local_size_x;
    let tail = format!("{x}, {y}, {count}, {receipt}, {line});");
    let cuda=emit_ptx(&kernel).map_or_else(|_|reject(),|ptx|{
        let text=escape_c_str(&ptx);
        format!("pv_cuda_run((pv_cuda_inputs){{.ptx=\"{text}\", .entry=\"{entry}\", .width={width}, .fields={{{fields}}}, .a={a}}}, {tail}")
    });
    let hip = emit_hip(&kernel).map_or_else(|_| reject(), |src| {
        let text = escape_c_str(&src);
        let h_entry = hip_entry(&kernel);
        format!("pv_hip_run((pv_hip_inputs){{.image=\"{text}\", .entry=\"{h_entry}\", .width={width}, .fields={{{fields}}}, .a={a}}}, {tail}")
    });
    let Ok(words) = emit_spirv_words(&kernel) else {
        return (cuda, hip, reject());
    };
    if width != 64 {
        return (cuda, hip, reject());
    }
    let bytes = words.len() * 4;
    let data = words
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let entry = escape_c_str(&kernel.name);
    let version = env!("CARGO_PKG_VERSION");
    let vulkan = format!(
        "static const uint32_t shader[]={{ {data} }};\npv_vk_run((prpl_vk_kernel){{.words=shader,.bytes={bytes},.entry=\"{entry}\",.kind={kind},.target.compiler=\"{version}\"}}, {a}, {tail}"
    );
    (cuda, hip, vulkan)
}
