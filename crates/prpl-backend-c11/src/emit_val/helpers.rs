//! Pure analysis, wrapper-signature, CSV loader, and builtin-registry helpers for `ValEmitter`.

use crate::emit_val_ext::c_fn_ident;
use crate::escape_c_str;
use prpl_check::Ty;
use prpl_pir::visit::{self, Visitor};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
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

struct OuterMutation<'a> {
    module: &'a PirModule,
    local_yield: bool,
    in_callee: bool,
    reachable: Vec<usize>,
}

impl OuterMutation<'_> {
    fn is_isolated_scalar_call(&self, function: &PirFn) -> bool {
        self.module.main_stmts.is_empty()
            && matches!(function.ret, Ty::Int | Ty::Float | Ty::Bool)
            && !function.mut_params.contains(&true)
            && function.decorators.is_empty()
            && function
                .params
                .iter()
                .all(|(_, ty)| matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Text))
    }

    // Shared handles can escape without a mut parameter. Visit every reachable
    // overload once, including cycles, without recursively walking the call stack.
    fn call_retains(&mut self, callee: &str) -> bool {
        for (index, function) in self.module.functions.iter().enumerate() {
            if function.name != callee {
                continue;
            }
            if self.is_isolated_scalar_call(function) {
                continue;
            }
            if function.mut_params.contains(&true) || !function.decorators.is_empty() {
                return true;
            }
            if !self.reachable.contains(&index) {
                self.reachable.push(index);
            }
        }
        self.module.externs.iter().any(|f| f.name == callee)
    }
}

impl Visitor for OuterMutation<'_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        let mutates = match expr {
            PirExpr::Call { callee, .. } => self.call_retains(callee),
            PirExpr::MethodCall {
                receiver, method, ..
            } if method == "push"
                && matches!(receiver.as_ref(), PirExpr::Var(module, _) if module == "queue") =>
            {
                false
            }
            PirExpr::MethodCall { method, .. } => matches!(
                method.as_str(),
                "push"
                    | "put"
                    | "set"
                    | "get_or_make"
                    | "delete"
                    | "mock"
                    | "mock_down"
                    | "pop"
                    | "run"
            ),
            PirExpr::IndirectCall { .. } | PirExpr::Lambda { .. } => true,
            PirExpr::ForExpr(stmt) => {
                // This expression collects its own yields. Their operands can still mutate outer state.
                let previous = std::mem::replace(&mut self.local_yield, true);
                let result = self.stmt(stmt);
                self.local_yield = previous;
                return result;
            }
            _ => false,
        };
        if mutates {
            return Err(());
        }
        visit::walk_expr(self, expr)
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Assign { value, .. } if !expr_is_pure_scalar(value) => return Err(()),
            PirStmt::Yield(_) if !self.local_yield => return Err(()),
            PirStmt::Return(_) if !self.in_callee => return Err(()),
            PirStmt::AssignTarget { .. } | PirStmt::Defer(_) => return Err(()),
            _ => {}
        }
        visit::walk_stmt(self, stmt)
    }
}

pub(super) fn body_retains_loop_alloc(module: &PirModule, stmts: &[PirStmt]) -> bool {
    !can_rewind_loop(module, None, stmts)
}

pub(super) fn can_rewind_loop(
    module: &PirModule,
    condition: Option<&PirExpr>,
    body: &[PirStmt],
) -> bool {
    let mut effects = OuterMutation {
        module,
        local_yield: false,
        in_callee: false,
        reachable: Vec::new(),
    };
    if condition.is_some_and(|expr| effects.expr(expr).is_err()) || effects.block(body).is_err() {
        return false;
    }
    effects.in_callee = true;
    let mut next = 0;
    while let Some(&index) = effects.reachable.get(next) {
        if effects.block(&module.functions[index].body).is_err() {
            return false;
        }
        next += 1;
    }
    true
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
         \x20   const char *_fail_st = getenv(PRPL_ENV_FAIL_STAGE);\n\
         \x20   if (_fail_st && strcmp(_fail_st, \"{est}\") == 0) return prpl_stage_make_node_err(\"Disconnected\", PRPL_MSG_STAGE_FAILED);\n\
         \x20   const char *_st_addr = getenv(PRPL_ENV_STAGE_ADDRESS(\"{upper}\"));\n\
         \x20   if (!_st_addr || !_st_addr[0]) _st_addr = getenv(PRPL_ENV_STAGE_ADDR);\n\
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

pub(super) fn is_known_c11_builtin(name: &str) -> bool {
    prpl_stdlib::lookup_builtin(name).is_some()
        && !matches!(name, "print" | "assert" | "sizeof" | "offsetof" | "assume")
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
    (
        "http",
        &[
            "get",
            "post",
            "put",
            "delete",
            "request",
            "fetch",
            "fetch_stream",
            "serve",
            "serve_tls",
            "serve_fixed",
            "Router",
            "route",
            "json",
            "text",
            "sse",
            "stream",
            "params",
            "with_params",
        ],
    ),
    ("db", &["query", "query_with", "exec", "redis"]),
    (
        "testing",
        &["mock", "mock_down", "tempdir", "run", "snapshot"],
    ),
    ("html", &["escape"]),
    (
        "decimal",
        &[
            "parse", "add", "sub", "mul", "div", "round", "cmp", "from_int", "to_float",
        ],
    ),
    (
        "iso",
        &[
            "email",
            "e164",
            "country_code",
            "currency",
            "iban",
            "uuid",
            "uuid_v7",
            "uuid_v4",
            "url",
            "ip_addr",
            "semver",
        ],
    ),
    (
        "map",
        &[
            "new", "set", "get", "has", "remove", "keys", "values", "len", "merge",
        ],
    ),
    (
        "set",
        &[
            "new",
            "from_list",
            "add",
            "remove",
            "has",
            "len",
            "union",
            "intersection",
            "difference",
        ],
    ),
    (
        "buf",
        &[
            "new",
            "push",
            "extend",
            "len",
            "is_empty",
            "freeze",
            "text_new",
            "text_push",
            "text_finish",
        ],
    ),
    ("once", &["new", "is_set", "set", "get", "get_or"]),
    ("pool", &["new", "release", "acquire", "len", "capacity"]),
    (
        "bytes",
        &[
            "from_text",
            "to_text",
            "to_hex",
            "from_hex",
            "len",
            "slice",
            "concat",
            "eq",
            "crc32",
            "char_code",
            "from_char_code",
        ],
    ),
    (
        "crypto",
        &[
            "sha256",
            "hmac_sha256",
            "hkdf_sha256",
            "encrypt",
            "decrypt",
            "constant_time_eq",
            "random_hex",
        ],
    ),
    (
        "bpe",
        &[
            "load",
            "load_handle",
            "vocab_size",
            "encode",
            "encode_with",
            "encode_flat",
            "decode",
            "decode_with",
        ],
    ),
    ("os", &["run"]),
    (
        "encoding",
        &[
            "base64_encode",
            "base64_decode",
            "base64url_encode",
            "base64url_decode",
            "base32_encode",
            "base32_decode",
            "hex_encode",
            "hex_decode",
            "basic_auth",
        ],
    ),
    (
        "time",
        &[
            "parse_rfc3339",
            "parse_date",
            "format_rfc3339",
            "format_date",
            "utc_now_ms",
            "utc_now_ns",
            "monotonic_ns",
            "from_ms",
            "from_secs",
            "from_mins",
            "from_hours",
            "from_days",
            "add_ms",
            "diff_ms",
            "from_unix_secs",
            "to_unix_secs",
            "year",
            "month",
            "day",
            "hour",
            "minute",
            "second",
        ],
    ),
    (
        "text",
        &[
            "trim",
            "upper",
            "lower",
            "replace",
            "join",
            "split",
            "byte_at",
            "byte_len",
            "sha256",
            "fmt",
            "url_encode",
            "shell_escape",
            "regex_escape",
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
            "safe_path",
            "sha256",
            "lock_directory",
            "modified_seconds",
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
            "replace",
            "split",
            "search_file",
            "search_files",
        ],
    ),
    (
        "log",
        &["debug", "info", "warn", "error", "child", "set_level"],
    ),
];

pub(super) fn native_module_methods(module: &str) -> Option<&'static [&'static str]> {
    KNOWN_STD_METHODS
        .iter()
        .find(|(name, _)| *name == module)
        .map(|(_, methods)| *methods)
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
