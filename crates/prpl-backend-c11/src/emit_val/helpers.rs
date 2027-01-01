//! Pure analysis, wrapper-signature, CSV loader, and builtin-registry helpers for `ValEmitter`.

use crate::emit_val_ext::c_fn_ident;
use crate::escape_c_str;
use prpl_check::Ty;
#[cfg(test)]
use prpl_pir::PirExpr;
use prpl_pir::{PirFn, PirModule, PirStmt};
use std::fmt::Write as _;

pub(super) use super::arguments::needs_member_names;
pub(super) use super::rewind_analysis::*;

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

fn fn_has_loop(f: &PirFn) -> bool {
    use prpl_pir::visit::Visitor;
    struct LoopFinder;
    impl Visitor for LoopFinder {
        type Break = ();

        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            if matches!(
                stmt,
                PirStmt::ForRange { .. }
                    | PirStmt::ForEach { .. }
                    | PirStmt::While { .. }
                    | PirStmt::Forever { .. }
            ) {
                return Err(());
            }
            prpl_pir::visit::walk_stmt(self, stmt)
        }
    }
    LoopFinder.block(&f.body).is_err()
}

fn boxed_size_prefix(f: &PirFn) -> &'static str {
    if !f.markers.is_hot && !f.markers.inferred_hot && !fn_has_loop(f) {
        "PRPL_MINSIZE "
    } else {
        ""
    }
}

fn marker_c_attr(f: &PirFn) -> &'static str {
    if f.markers.is_cold || f.markers.inferred_cold {
        "__attribute__((cold)) "
    } else if f.markers.is_hot || f.markers.inferred_hot {
        "__attribute__((hot)) "
    } else {
        ""
    }
}

pub(super) fn fn_raw_c_signature(f: &PirFn, cid: &str) -> String {
    let size = boxed_size_prefix(f);
    let attr = marker_c_attr(f);
    if f.mut_params.iter().any(|m| *m) {
        let params = super::arguments::mutable_parameters(f);
        format!("{size}static {attr}prpl_val_t prpl_fn_raw_{cid}({params})")
    } else {
        format!(
            "{size}static {attr}prpl_val_t prpl_fn_raw_{cid}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv)"
        )
    }
}

pub(super) fn emit_fn_wrapper(
    out: &mut String,
    f: &PirFn,
    is_ov: bool,
    cid: &str,
    package: Option<usize>,
    external: bool,
) {
    let pub_sig = fn_c_signature_linked(f, is_ov, external);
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
    if let Some(index) = package {
        let _ = writeln!(
            out,
            "    size_t _previous_owner = prpl_package_id; prpl_package_id = {index};"
        );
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
        let pass = super::arguments::forwarded_arguments(f);
        let _ = writeln!(
            out,
            "    prpl_val_t _res = prpl_fn_raw_{cid}({});",
            pass.join(", ")
        );
    } else if f.is_isolated {
        out.push_str(
            "    prpl_val_t _res = pv_null();\n    prpl_unwind_frame_t _iso;\n    memset(&_iso, 0, sizeof(_iso));\n    _iso.prev = g_prpl_unwind;\n    prpl_enter_frame(&_iso);\n    if (setjmp(_iso.jb) == 0) {\n",
        );
        let _ = writeln!(
            out,
            "        _res = prpl_fn_raw_{cid}(_env, _argc, _argv);\n    }}\n    if (g_prpl_in_fault) {{\n        g_prpl_in_fault = false;\n        _res = pv_err(\"Fault\", g_prpl_fault_msg);\n    }}\n    g_prpl_unwind = _iso.prev;"
        );
    } else if !f.decorators.is_empty() {
        let _ = writeln!(out, "    prpl_val_t _w = pv_fn(prpl_fn_raw_{cid}, NULL);");
        for dec in f.decorators.iter().rev() {
            let dcid = c_fn_ident(dec);
            let _ = writeln!(out, "    _w = prpl_fn_{dcid}(NULL, 1, &_w);");
        }
        out.push_str("    prpl_val_t _res = pv_call_val(_w, _argc, _argv);\n");
    } else {
        let _ = writeln!(
            out,
            "    prpl_val_t _res = prpl_fn_raw_{cid}(_env, _argc, _argv);"
        );
    }
    if package.is_some() {
        out.push_str("    prpl_package_id = _previous_owner;\n");
    }
    emit_wrapper_epilogue(out, f, eff_span.is_some());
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

pub(super) fn fn_c_signature_linked(f: &PirFn, is_overload: bool, external: bool) -> String {
    let size = boxed_size_prefix(f);
    let storage = if external { "" } else { "static " };
    let cid = c_fn_ident(&f.name);
    let suffix = if is_overload { "__impl" } else { "" };
    if f.mut_params.iter().any(|m| *m) {
        let params = super::arguments::mutable_parameters(f);
        format!("{size}{storage}prpl_val_t prpl_fn_{cid}{suffix}({params})")
    } else {
        format!(
            "{size}{storage}prpl_val_t prpl_fn_{cid}{suffix}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv)"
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

pub(crate) fn is_known_c11_builtin(name: &str) -> bool {
    prpl_stdlib::lookup_builtin(name).is_some()
        && !matches!(name, "print" | "assert" | "sizeof" | "offsetof" | "assume")
}

const KNOWN_STD_METHODS: &[(&str, &[&str])] = &[
    ("math", prpl_stdlib::math::ALL_NAMES),
    ("cert", prpl_stdlib::catalog_wave_b2::CERT_NAMES),
    ("compress", prpl_stdlib::catalog_wave_b2::COMPRESS_NAMES),
    ("ui", prpl_stdlib::catalog_wave_b2::UI_NAMES),
    ("hid", prpl_stdlib::catalog_wave_c3::HID_NAMES),
    ("usb", prpl_stdlib::catalog_wave_c3::USB_NAMES),
    ("sdio", prpl_stdlib::catalog_wave_c3::SDIO_NAMES),
    ("ram", prpl_stdlib::catalog_wave_c3::RAM_NAMES),
    ("ble", prpl_stdlib::catalog_wave_c3::BLE_NAMES),
    ("wifi", prpl_stdlib::catalog_wave_c3::WIFI_NAMES),
    ("mqtt", prpl_stdlib::catalog_wave_c3::MQTT_NAMES),
    ("coap", prpl_stdlib::catalog_wave_c3::COAP_NAMES),
    ("quic", prpl_stdlib::catalog_wave_c3::QUIC_NAMES),
    ("grpc", prpl_stdlib::catalog_wave_c3::GRPC_NAMES),
    ("rpc", prpl_stdlib::catalog_wave_c3::RPC_NAMES),
    ("pqc", prpl_stdlib::catalog_wave_c3::PQC_NAMES),
    ("array", prpl_stdlib::array::NAMES),
    ("fft", prpl_stdlib::fft::NAMES),
    ("interpolate", prpl_stdlib::interpolate::NAMES),
    ("sparse", prpl_stdlib::sparse::NAMES),
    ("spatial", prpl_stdlib::spatial::NAMES),
    ("ndimage", prpl_stdlib::ndimage::NAMES),
    ("integrate", prpl_stdlib::integrate::NAMES),
    ("optimize", prpl_stdlib::optimize::NAMES),
    ("sort", prpl_stdlib::sort::NAMES),
    ("search", prpl_stdlib::search::NAMES),
    ("plot", prpl_stdlib::plot::NAMES),
    ("linalg", prpl_stdlib::linalg::NAMES),
    ("signal", prpl_stdlib::signal::NAMES),
    ("frame", prpl_stdlib::frame::NAMES),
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
            "sub_borrow",
            "rotl",
            "rotr",
            "popcount",
            "clz",
            "ctz",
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
    ("http", prpl_stdlib::catalog_sys::HTTP_NATIVE_NAMES),
    ("net", prpl_stdlib::catalog_sys::NET_NATIVE_NAMES),
    ("path", prpl_stdlib::path::NAMES),
    (
        "db",
        &[
            "query",
            "query_with",
            "exec",
            "copy_in",
            "listen",
            "notify",
            "redis",
        ],
    ),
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
    ("iso", prpl_stdlib::catalog_wave_b2::ISO_NATIVE_NAMES),
    ("graph", prpl_stdlib::GRAPH_NAMES),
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
    ("crypto", prpl_stdlib::catalog_wave_b2::CRYPTO_NATIVE_NAMES),
    (
        "bpe",
        &[
            "load",
            "load_handle",
            "close",
            "last_error",
            "vocab_size",
            "encode",
            "encode_with",
            "encode_flat",
            "encode_literal",
            "encode_pair",
            "offsets",
            "decode",
            "decode_with",
        ],
    ),
    ("os", prpl_stdlib::catalog_sys::OS_NATIVE_NAMES),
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
            "sample",
            "utc_now_ms",
            "utc_now_ns",
            "monotonic_ns",
            "from_ms",
            "from_secs",
            "from_mins",
            "from_hours",
            "from_days",
            "add_ms",
            "instant",
            "duration",
            "plain_date",
            "plain_time",
            "plain_datetime",
            "zoned",
            "resolve",
            "add_calendar_days",
            "format",
            "parse",
            "add_days",
            "diff_ms",
            "from_unix_secs",
            "to_unix_secs",
            "year",
            "month",
            "day",
            "hour",
            "minute",
            "second",
            "weekday",
            "day_of_year",
            "is_leap_year",
            "days_in_month",
            "add_months",
            "add_years",
            "sleep_ms",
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
            "contains",
            "starts_with",
            "ends_with",
            "slice",
            "byte_at",
            "byte_len",
            "sha256",
            "fmt",
            "url_encode",
            "shell_escape",
            "regex_escape",
        ],
    ),
    ("stats", prpl_stdlib::inference::NAMES),
    ("json", &["parse", "decode", "format"]),
    ("csv", &["parse", "write"]),
    ("data", &["parse", "format"]),
    ("mem", &["rss_bytes", "used", "peak"]),
    ("probe", &["steps", "bytes"]),
    ("fixed", prpl_stdlib::fixed::NAMES),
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
    ("fs", prpl_stdlib::catalog_sys::FS_NATIVE_NAMES),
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

pub(super) fn is_supported_native_method(module: &str, method: &str, methods: &[&str]) -> bool {
    methods.contains(&method) || (module == "http" && matches!(method, "app" | "openapi"))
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

#[cfg(test)]
#[path = "helpers_tests.rs"]
mod extra_tests;
