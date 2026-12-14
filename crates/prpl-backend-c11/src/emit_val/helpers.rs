//! Pure analysis, wrapper-signature, CSV loader, and builtin-registry helpers for `ValEmitter`.

use crate::emit_val_ext::c_fn_ident;
use crate::escape_c_str;
use prpl_check::{RecordSchema, Ty};
use prpl_pir::{PirExpr, PirFn, PirIndexItem, PirModule, PirPrintPart, PirRecordField, PirStmt};
use prpl_syntax::ast::AssignOp;
use std::fmt::Write as _;

pub(super) fn expr_is_pure_scalar(e: &PirExpr) -> bool {
    match e {
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::ListLen(_) => true,
        PirExpr::Var(_, ty)
        | PirExpr::Field { ty, .. }
        | PirExpr::FieldExpr { ty, .. }
        | PirExpr::Call { ret_ty: ty, .. }
        | PirExpr::MethodCall { ret_ty: ty, .. } => matches!(ty, Ty::Int | Ty::Float | Ty::Bool),
        PirExpr::Unary { expr, .. } => expr_is_pure_scalar(expr),
        PirExpr::Binary {
            left, right, ty, ..
        } => {
            matches!(ty, Ty::Int | Ty::Float | Ty::Bool)
                && expr_is_pure_scalar(left)
                && expr_is_pure_scalar(right)
        }
        _ => false,
    }
}

fn expr_may_mutate_outer(module: &PirModule, e: &PirExpr) -> bool {
    match e {
        PirExpr::Call { callee, args, .. } => {
            let fn_mutates = module
                .functions
                .iter()
                .any(|f| f.name == *callee && f.mut_params.iter().any(|m| *m))
                || module.externs.iter().any(|ex| ex.name == *callee);
            fn_mutates || args.iter().any(|a| expr_may_mutate_outer(module, a))
        }
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            matches!(
                method.as_str(),
                "push" | "put" | "set" | "mock" | "mock_down" | "pop" | "run"
            ) || expr_may_mutate_outer(module, receiver)
                || args.iter().any(|a| expr_may_mutate_outer(module, a))
        }
        PirExpr::IndirectCall { .. } | PirExpr::Lambda { .. } => true,
        PirExpr::Unary { expr, .. }
        | PirExpr::As { expr, .. }
        | PirExpr::CheckRange { expr, .. }
        | PirExpr::Is { expr, .. }
        | PirExpr::Spread(expr) => expr_may_mutate_outer(module, expr),
        PirExpr::Binary { left, right, .. }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        }
        | PirExpr::Range {
            start: left,
            end: right,
            ..
        } => expr_may_mutate_outer(module, left) || expr_may_mutate_outer(module, right),
        PirExpr::OrElse { left, fallback, .. } => {
            expr_may_mutate_outer(module, left) || expr_may_mutate_outer(module, fallback)
        }
        PirExpr::List { items, .. } => items
            .iter()
            .any(|(_, it)| expr_may_mutate_outer(module, it)),
        PirExpr::RecordLit { fields, .. } => fields.iter().any(|f| match f {
            PirRecordField::Spread(ex) | PirRecordField::Field { value: ex, .. } => {
                expr_may_mutate_outer(module, ex)
            }
        }),
        PirExpr::Format(parts) => parts.iter().any(|p| match p {
            PirPrintPart::Expr(ex, _) => expr_may_mutate_outer(module, ex),
            PirPrintPart::Lit(_) => false,
        }),
        PirExpr::FieldExpr { base, .. } => expr_may_mutate_outer(module, base),
        PirExpr::Slice { base, items, .. } => {
            expr_may_mutate_outer(module, base)
                || items.iter().any(|it| match it {
                    PirIndexItem::Single(ex) => expr_may_mutate_outer(module, ex),
                    PirIndexItem::Slice {
                        start, end, step, ..
                    } => {
                        start
                            .as_deref()
                            .is_some_and(|s| expr_may_mutate_outer(module, s))
                            || end
                                .as_deref()
                                .is_some_and(|e| expr_may_mutate_outer(module, e))
                            || step
                                .as_deref()
                                .is_some_and(|st| expr_may_mutate_outer(module, st))
                    }
                })
        }
        PirExpr::ForExpr(stmt) => stmt_may_mutate_outer(module, stmt),
        _ => false,
    }
}

fn stmt_may_mutate_outer(module: &PirModule, s: &PirStmt) -> bool {
    match s {
        PirStmt::Assign { .. } | PirStmt::AssignTarget { .. } | PirStmt::Defer(_) => true,
        PirStmt::Let { value, .. }
        | PirStmt::LetPattern { value, .. }
        | PirStmt::Expr(value)
        | PirStmt::Yield(value) => expr_may_mutate_outer(module, value),
        PirStmt::Return(Some(v)) => expr_may_mutate_outer(module, v),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            expr_may_mutate_outer(module, cond)
                || then_body.iter().any(|st| stmt_may_mutate_outer(module, st))
                || else_body.iter().any(|st| stmt_may_mutate_outer(module, st))
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::CapFor { body, .. }
        | PirStmt::MemLimit { body, .. } => body.iter().any(|st| stmt_may_mutate_outer(module, st)),
        _ => false,
    }
}

pub(super) fn body_retains_loop_alloc(module: &PirModule, stmts: &[PirStmt]) -> bool {
    stmts.iter().any(|s| match s {
        PirStmt::Yield(_)
        | PirStmt::Return(_)
        | PirStmt::AssignTarget { .. }
        | PirStmt::Defer(_) => true,
        PirStmt::Assign { op, value, .. } => {
            let scalar_arith = matches!(
                op,
                AssignOp::Add | AssignOp::Sub | AssignOp::Mul | AssignOp::Div
            ) && expr_is_pure_scalar(value);
            let scalar_set = *op == AssignOp::Set && expr_is_pure_scalar(value);
            !(scalar_arith || scalar_set) || expr_may_mutate_outer(module, value)
        }
        PirStmt::Let { value, .. } | PirStmt::LetPattern { value, .. } | PirStmt::Expr(value) => {
            expr_may_mutate_outer(module, value)
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            expr_may_mutate_outer(module, cond)
                || body_retains_loop_alloc(module, then_body)
                || body_retains_loop_alloc(module, else_body)
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::CapFor { body, .. }
        | PirStmt::MemLimit { body, .. } => body_retains_loop_alloc(module, body),
        _ => false,
    })
}

pub(super) fn fn_needs_wrapper(f: &PirFn) -> bool {
    !f.decorators.is_empty()
        || f.is_isolated
        || f.is_checkpoint
        || f.stage_name.is_some()
        || f.span_name.is_some()
}

pub(super) fn emit_stage_server_dispatch(out: &mut String, module: &PirModule) {
    let stages: Vec<(&str, String)> = module
        .functions
        .iter()
        .filter_map(|f| {
            let st = f.stage_name.as_deref()?;
            if f.mut_params.iter().any(|m| *m) {
                return None;
            }
            Some((st, c_fn_ident(&f.name)))
        })
        .collect();
    if stages.is_empty() {
        return;
    }
    out.push_str(
        "#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)\n\
         \x20   const char *_srv_stage = NULL;\n\
         \x20   const char *_srv_listen = \"0.0.0.0:9001\";\n\
         \x20   for (int _si = 1; _si + 1 < _c_argc; ++_si) {\n\
         \x20       if (strcmp(_c_argv[_si], \"--serve-stage\") == 0) { _srv_stage = _c_argv[++_si]; }\n\
         \x20       else if (strcmp(_c_argv[_si], \"--listen\") == 0) { _srv_listen = _c_argv[++_si]; }\n\
         \x20   }\n\
         \x20   if (_srv_stage) {\n",
    );
    for (st, cid) in &stages {
        let est = escape_c_str(st);
        let _ = writeln!(
            out,
            "        if (strcmp(_srv_stage, \"{est}\") == 0) return prpl_stage_serve_loop(_srv_listen, \"{est}\", prpl_fn_raw_{cid});"
        );
    }
    out.push_str(
        "        fprintf(stderr, \"Unknown @stage '%s'\\n\", _srv_stage);\n\
         \x20       return 3;\n\
         \x20   }\n\
         #endif\n",
    );
}

pub(super) fn fn_raw_c_signature(f: &PirFn, cid: &str) -> String {
    if f.mut_params.iter().any(|m| *m) {
        let params = f
            .params
            .iter()
            .zip(f.mut_params.iter())
            .map(|((n, _), is_m)| {
                if *is_m {
                    format!("prpl_val_t *prpl_p_{n}")
                } else {
                    format!("prpl_val_t prpl_v_{n}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("static prpl_val_t prpl_fn_raw_{cid}({params})")
    } else {
        format!(
            "static prpl_val_t prpl_fn_raw_{cid}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv)"
        )
    }
}

pub(super) fn emit_fn_wrapper(out: &mut String, f: &PirFn, is_ov: bool, cid: &str) {
    let pub_sig = fn_c_signature(f, is_ov);
    let _ = writeln!(out, "{pub_sig} {{");
    let has_mut = f.mut_params.iter().any(|m| *m);
    if !has_mut {
        out.push_str("    (void)_env;\n");
    }
    if let Some(st) = &f.stage_name
        && !has_mut
    {
        emit_stage_rpc_check(out, st);
    }
    let eff_span = f
        .span_name
        .clone()
        .or_else(|| f.stage_name.as_ref().map(|s| format!("stage.{s}")));
    if let Some(sname) = &eff_span {
        let _ = writeln!(
            out,
            "    prpl_otel_span_t _osp = prpl_otel_span_enter(\"{}\");",
            escape_c_str(sname)
        );
    }
    if has_mut {
        let pass: Vec<String> = f
            .params
            .iter()
            .zip(f.mut_params.iter())
            .map(|((n, _), is_m)| {
                if *is_m {
                    format!("prpl_p_{n}")
                } else {
                    format!("prpl_v_{n}")
                }
            })
            .collect();
        let _ = writeln!(
            out,
            "    prpl_val_t _res = prpl_fn_raw_{cid}({});",
            pass.join(", ")
        );
        emit_wrapper_epilogue(out, f, eff_span.is_some());
        return;
    }
    if f.is_isolated {
        out.push_str(
            "    prpl_val_t _res = pv_null();\n    prpl_unwind_frame_t _iso;\n    memset(&_iso, 0, sizeof(_iso));\n    _iso.prev = g_prpl_unwind;\n    g_prpl_unwind = &_iso;\n    if (setjmp(_iso.jb) == 0) {\n",
        );
        let _ = writeln!(
            out,
            "        _res = prpl_fn_raw_{cid}(_env, _argc, _argv);\n    }}\n    if (g_prpl_in_fault) {{\n        g_prpl_in_fault = false;\n        _res = pv_err(\"Fault\", g_prpl_fault_msg);\n    }}\n    g_prpl_unwind = _iso.prev;"
        );
        emit_wrapper_epilogue(out, f, eff_span.is_some());
    } else if !f.decorators.is_empty() {
        let _ = writeln!(out, "    prpl_val_t _w = pv_fn(prpl_fn_raw_{cid}, NULL);");
        for dec in f.decorators.iter().rev() {
            let dcid = c_fn_ident(dec);
            let _ = writeln!(out, "    _w = prpl_fn_{dcid}(NULL, 1, &_w);");
        }
        out.push_str("    prpl_val_t _res = pv_call_val(_w, _argc, _argv);\n");
        emit_wrapper_epilogue(out, f, eff_span.is_some());
    } else {
        let _ = writeln!(
            out,
            "    prpl_val_t _res = prpl_fn_raw_{cid}(_env, _argc, _argv);"
        );
        emit_wrapper_epilogue(out, f, eff_span.is_some());
    }
}

fn emit_stage_rpc_check(out: &mut String, stage_name: &str) {
    let est = escape_c_str(stage_name);
    let upper: String = stage_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let _ = writeln!(
        out,
        "#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)\n\
         \x20   const char *_fail_st = getenv(\"PRPL_FAIL_STAGE\");\n\
         \x20   if (_fail_st && strcmp(_fail_st, \"{est}\") == 0) return prpl_stage_make_node_err(\"Disconnected\", \"stage failed\");\n\
         \x20   const char *_st_addr = getenv(\"PRPL_STAGE_{upper}_ADDR\");\n\
         \x20   if (!_st_addr || !_st_addr[0]) _st_addr = getenv(\"PRPL_STAGE_ADDR\");\n\
         \x20   if (_st_addr && _st_addr[0]) return prpl_stage_client_call(\"{est}\", _st_addr, _argc, _argv);\n\
         #endif"
    );
}

fn emit_wrapper_epilogue(out: &mut String, f: &PirFn, has_span: bool) {
    if f.is_checkpoint {
        let _ = writeln!(
            out,
            "    prpl_checkpoint_emit_json(\"{}\", _res);",
            escape_c_str(&f.name)
        );
    }
    if has_span {
        out.push_str("    prpl_otel_span_exit(&_osp);\n");
    }
    out.push_str("    return _res;\n}\n\n");
}

pub(super) fn fn_c_signature(f: &PirFn, is_overload: bool) -> String {
    let cid = c_fn_ident(&f.name);
    let suffix = if is_overload { "__impl" } else { "" };
    if f.mut_params.iter().any(|m| *m) {
        let params = f
            .params
            .iter()
            .zip(f.mut_params.iter())
            .map(|((n, _), is_m)| {
                if *is_m {
                    format!("prpl_val_t *prpl_p_{n}")
                } else {
                    format!("prpl_val_t prpl_v_{n}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("static prpl_val_t prpl_fn_{cid}{suffix}({params})")
    } else {
        format!(
            "static prpl_val_t prpl_fn_{cid}{suffix}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv)"
        )
    }
}

pub(super) fn scalar_c_type(ty: &Ty) -> &'static str {
    match ty {
        Ty::Float => "double",
        Ty::Bool => "bool",
        Ty::Text => "const char *",
        _ => "int64_t",
    }
}

pub(super) fn emit_val_csv_loader(out: &mut String, schema: &RecordSchema) {
    let name = &schema.name;
    let fc = schema.fields.len();
    let _ = writeln!(
        out,
        "static prpl_val_t pv_load_csv_{name}(const char *path) {{"
    );
    out.push_str(
        "#ifdef PRPL_WASM_NO_FS\n\
         \x20   (void)path; return pv_err(\"ValidationError\", \"filesystem capability disabled\");\n\
         #else\n\
         \x20   FILE *fp = fopen(path, \"r\");\n\
         \x20   if (!fp) return pv_err(\"ValidationError\", \"cannot open csv\");\n\
         \x20   char buf[4096];\n\
         \x20   if (!fgets(buf, (int)sizeof(buf), fp)) { fclose(fp); return pv_err(\"ValidationError\", \"empty csv\"); }\n\
         \x20   prpl_chomp(buf);\n",
    );
    let _ = writeln!(out, "    int col_idx[{fc}];");
    let _ = writeln!(out, "    for (int i = 0; i < {fc}; ++i) col_idx[i] = -1;");
    out.push_str(
        "    int c = 0; char *tok = buf;\n\
         \x20   while (tok) { char *comma = strchr(tok, ','); if (comma) *comma = '\\0';\n",
    );
    for (idx, f) in schema.fields.iter().enumerate() {
        let _ = writeln!(
            out,
            "        if (strcmp(tok, \"{}\") == 0) col_idx[{idx}] = c;",
            f.name
        );
    }
    out.push_str(
        "        tok = comma ? comma + 1 : NULL; c++; }\n\
         \x20   prpl_val_t rows = pv_list_new();\n\
         \x20   while (fgets(buf, (int)sizeof(buf), fp)) {\n\
         \x20       prpl_chomp(buf); if (buf[0] == '\\0') continue;\n\
         \x20       char *cols[64]; int nc = 0; char *p = buf;\n\
         \x20       while (p && nc < 64) { char *cm = strchr(p, ','); if (cm) *cm = '\\0'; cols[nc++] = p; p = cm ? cm + 1 : NULL; }\n\
         \x20       prpl_val_t rec = pv_rec_new();\n",
    );
    for (idx, f) in schema.fields.iter().enumerate() {
        emit_csv_field_assign(out, idx, f);
    }
    out.push_str("        pv_list_push_mut(rows.as.list, rec);\n    }\n    fclose(fp);\n    return rows;\n#endif\n}\n\n");
}

fn emit_csv_field_assign(out: &mut String, idx: usize, f: &prpl_check::FieldInfo) {
    let _ = writeln!(
        out,
        "        const char *raw_{idx} = (col_idx[{idx}] >= 0 && col_idx[{idx}] < nc) ? cols[col_idx[{idx}]] : \"\";"
    );
    match f.ty {
        Ty::Int => {
            let def = f.default_int.unwrap_or(0);
            let _ = writeln!(
                out,
                "        int64_t val_{idx} = raw_{idx}[0] ? strtoll(raw_{idx}, NULL, 10) : INT64_C({def});\n        pv_rec_set_mut(rec.as.rec, \"{}\", pv_int(val_{idx}));",
                f.name
            );
        }
        Ty::Float => {
            let _ = writeln!(
                out,
                "        pv_rec_set_mut(rec.as.rec, \"{}\", pv_float(strtod(raw_{idx}, NULL)));",
                f.name
            );
        }
        Ty::Bool => {
            let _ = writeln!(
                out,
                "        pv_rec_set_mut(rec.as.rec, \"{}\", pv_bool(strcmp(raw_{idx}, \"true\") == 0));",
                f.name
            );
        }
        _ => {
            let def = f.default_text.as_deref().unwrap_or("");
            let _ = writeln!(
                out,
                "        const char *str_{idx} = raw_{idx}[0] ? prpl_rt_strdup(raw_{idx}) : \"{}\";\n        pv_rec_set_mut(rec.as.rec, \"{}\", pv_text(str_{idx}));",
                escape_c_str(def),
                f.name
            );
        }
    }
}

pub(super) fn is_known_c11_builtin(name: &str) -> bool {
    matches!(
        name,
        "len"
            | "byte_len"
            | "div"
            | "float"
            | "int"
            | "text"
            | "is_ok"
            | "is_err"
            | "abs"
            | "sqrt"
            | "floor"
            | "round"
            | "sum"
            | "mean"
            | "sort"
            | "filter"
            | "map"
            | "take"
            | "collect"
            | "sleep"
            | "first"
            | "range"
            | "fill"
            | "crc32"
            | "matmul"
            | "read"
            | "read_lines"
            | "read_chunks"
            | "now_ns"
            | "now_ms"
            | "write"
            | "env"
            | "any"
    )
}

const KNOWN_STD_METHODS: &[(&str, &[&str])] = &[
    ("queue", &["ring", "push", "pop", "items", "len"]),
    (
        "board",
        &[
            "open",
            "put",
            "set",
            "get",
            "get_or_make",
            "len",
            "keys",
            "delete",
        ],
    ),
    (
        "bits",
        &[
            "add_carry",
            "and",
            "or",
            "xor",
            "shl",
            "shr",
            "not",
            "wrap_add",
            "wrap_sub",
            "wrap_mul",
        ],
    ),
    ("http", &["get", "serve", "serve_fixed"]),
    ("db", &["query", "query_with"]),
    (
        "testing",
        &["mock", "mock_down", "tempdir", "run", "snapshot"],
    ),
    ("html", &["escape"]),
    (
        "text",
        &[
            "trim", "upper", "lower", "replace", "join", "split", "byte_at", "byte_len",
        ],
    ),
    ("stats", &["mean", "median", "variance", "stddev"]),
    ("json", &["parse", "decode", "format"]),
    ("csv", &["parse"]),
    ("data", &["parse", "format"]),
    ("mem", &["rss_bytes", "used", "peak"]),
    (
        "meta",
        &[
            "version",
            "author",
            "about",
            "license",
            "git_rev",
            "lock_sha256",
        ],
    ),
    (
        "fs",
        &[
            "exists",
            "is_dir",
            "is_file",
            "file_size",
            "walk",
            "walk_opts",
            "is_stdin_pipe",
            "is_stdout_tty",
        ],
    ),
    (
        "regex",
        &[
            "is_match",
            "is_match_i",
            "find_all",
            "search_file",
            "search_files",
        ],
    ),
    (
        "log",
        &["debug", "info", "warn", "error", "child", "set_level"],
    ),
];

pub(super) fn is_known_std_method(module: &str, method: &str) -> bool {
    KNOWN_STD_METHODS
        .iter()
        .any(|(m, funcs)| *m == module && funcs.contains(&method))
}

#[cfg(test)]
mod helpers_tests {
    use super::*;

    #[test]
    fn test_is_known_c11_builtin() {
        assert!(is_known_c11_builtin("fill"));
        assert!(!is_known_c11_builtin("not_a_real_prpl_builtin_xyz"));
    }
}
