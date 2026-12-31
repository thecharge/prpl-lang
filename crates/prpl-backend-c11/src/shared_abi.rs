//! Shared library (`.so` / `.dylib`) C ABI wrapper & `.h` header generator (`prpl build --shared`).

use prpl_check::Ty;
use prpl_pir::{PirFn, PirModule};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

/// Typed error for shared-library C ABI emission and compilation.
#[derive(Debug, Clone)]
pub enum SharedAbiError {
    /// Failed to emit underlying C11 translation unit.
    Emit(String),
    /// Exported function signature is not supported by the shared C ABI.
    UnsupportedExport(String),
    /// Failed to write temporary C source file.
    Io(String),
    /// C compiler failed to link the shared library.
    Compile(String),
}

impl std::fmt::Display for SharedAbiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Emit(msg) => write!(f, "C11 shared emit failed: {msg}"),
            Self::UnsupportedExport(msg) => write!(f, "unsupported shared export: {msg}"),
            Self::Io(msg) => write!(f, "shared build I/O failed: {msg}"),
            Self::Compile(msg) => write!(f, "shared library link failed: {msg}"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AbiTy {
    Int,
    Float,
    Bool,
    Text,
    IntList,
    FloatList,
    Void,
}

impl AbiTy {
    fn from_ty(ty: &Ty) -> Option<Self> {
        match ty {
            Ty::Int => Some(Self::Int),
            Ty::Float => Some(Self::Float),
            Ty::Bool => Some(Self::Bool),
            Ty::Text | Ty::Unknown => Some(Self::Text),
            Ty::List(inner) if matches!(inner.as_ref(), Ty::Int) => Some(Self::IntList),
            Ty::List(inner) if matches!(inner.as_ref(), Ty::Float) => Some(Self::FloatList),
            Ty::Void => Some(Self::Void),
            _ => None,
        }
    }

    const fn is_list(self) -> bool {
        matches!(self, Self::IntList | Self::FloatList)
    }

    const fn c_param_type(self) -> &'static str {
        match self {
            Self::Int => "int64_t",
            Self::Float => "double",
            Self::Bool => "bool",
            Self::Text => "const char *",
            Self::IntList => "const int32_t *",
            Self::FloatList => "const double *",
            Self::Void => "void",
        }
    }

    const fn c_view_param_type(self) -> &'static str {
        match self {
            Self::IntList | Self::FloatList => "const prpl_view *",
            _ => self.c_param_type(),
        }
    }

    const fn c_ret_type(self) -> &'static str {
        match self {
            Self::Int | Self::IntList => "int64_t",
            Self::Float => "double",
            Self::Bool => "bool",
            Self::Text => "char *",
            Self::FloatList => "prpl_status",
            Self::Void => "void",
        }
    }
}

fn c_sig(f: &PirFn) -> Option<(Vec<(String, AbiTy)>, AbiTy)> {
    let mut params = Vec::with_capacity(f.params.len());
    for (name, ty) in &f.params {
        let abi = AbiTy::from_ty(ty)?;
        if matches!(abi, AbiTy::Void | AbiTy::IntList | AbiTy::FloatList) {
            return None;
        }
        params.push((name.clone(), abi));
    }
    let ret = AbiTy::from_ty(&f.ret)?;
    if matches!(ret, AbiTy::FloatList) {
        return None;
    }
    Some((params, ret))
}

fn resolve_export_sig(f: &PirFn) -> Result<(Vec<(String, AbiTy)>, AbiTy), SharedAbiError> {
    let mut params = Vec::with_capacity(f.params.len());
    for (name, ty) in &f.params {
        let Some(abi) = AbiTy::from_ty(ty).filter(|a| !matches!(a, AbiTy::Void)) else {
            return Err(SharedAbiError::UnsupportedExport(format!(
                "function `{}` parameter `{name}` has unsupported shared ABI type `{ty:?}`",
                f.name
            )));
        };
        params.push((name.clone(), abi));
    }
    let Some(ret) = AbiTy::from_ty(&f.ret) else {
        return Err(SharedAbiError::UnsupportedExport(format!(
            "function `{}` return type `{:?}` is unsupported by the shared ABI",
            f.name, f.ret
        )));
    };
    Ok((params, ret))
}

fn format_param_list(params: &[(String, AbiTy)], ret: AbiTy) -> String {
    let mut parts: Vec<String> = params
        .iter()
        .map(|(name, ty)| format!("{} {name}", ty.c_param_type()))
        .collect();
    if matches!(ret, AbiTy::IntList) {
        parts.push("int32_t **out_ids".to_owned());
    }
    if parts.is_empty() {
        return "void".to_owned();
    }
    parts.join(", ")
}

fn emit_wrapper_return(out: &mut String, ret: AbiTy) {
    match ret {
        AbiTy::Int => {
            out.push_str("    (void)_ok_call;\n");
            out.push_str("    int64_t _out = _ret.tag == PV_INT ? _ret.as.i : 0;\n");
            out.push_str("    prpl_arena_rewind(_mark);\n");
            out.push_str("    return _out;\n");
        }
        AbiTy::Float => {
            out.push_str("    (void)_ok_call;\n");
            out.push_str("    double _out = _ret.tag == PV_FLOAT ? _ret.as.f : 0.0;\n");
            out.push_str("    prpl_arena_rewind(_mark);\n");
            out.push_str("    return _out;\n");
        }
        AbiTy::Bool => {
            out.push_str("    (void)_ok_call;\n");
            out.push_str("    bool _out = pv_truthy(_ret);\n");
            out.push_str("    prpl_arena_rewind(_mark);\n");
            out.push_str("    return _out;\n");
        }
        AbiTy::Text => {
            out.push_str("    const char *_s = pv_to_str(_ret);\n");
            out.push_str("    size_t _n = strlen(_s);\n");
            out.push_str("    char *_copy = (char *)malloc(_n + 1u);\n");
            out.push_str("    if (_copy) memcpy(_copy, _s, _n + 1u);\n");
            out.push_str("    if (!_ok_call) { free(_copy); _copy = NULL; }\n");
            out.push_str("    prpl_arena_rewind(_mark);\n");
            out.push_str("    return _copy;\n");
        }
        AbiTy::IntList => {
            out.push_str("    (void)_ok_call;\n");
            out.push_str("    int64_t _out = 0;\n");
            out.push_str("    if (_ret.tag == PV_LIST && _ret.as.list) {\n");
            out.push_str("        int64_t _n = _ret.as.list->len;\n");
            out.push_str(
                "        if (_n > 0 && (uint64_t)_n <= PTRDIFF_MAX / sizeof(int32_t)) {\n",
            );
            out.push_str(
                "            int32_t *_buf = (int32_t *)malloc((size_t)_n * sizeof(int32_t));\n",
            );
            out.push_str("            if (_buf) {\n");
            out.push_str("                bool _ok = true;\n");
            out.push_str("                for (int64_t _i = 0; _i < _n; _i++) { prpl_val_t _v = pv_at(_ret.as.list, _i); if (_v.tag != PV_INT || _v.as.i < INT32_MIN || _v.as.i > INT32_MAX) { _ok = false; break; } _buf[_i] = (int32_t)_v.as.i; }\n");
            out.push_str("                if (_ok) { if (out_ids) *out_ids = _buf; _out = _n; } else { free(_buf); }\n");
            out.push_str("            }\n");
            out.push_str("        }\n");
            out.push_str("    }\n");
            out.push_str("    prpl_arena_rewind(_mark);\n");
            out.push_str("    return _out;\n");
        }
        AbiTy::FloatList | AbiTy::Void => {
            out.push_str("    (void)_ok_call;\n");
            out.push_str("    (void)_ret;\n");
            out.push_str("    prpl_arena_rewind(_mark);\n");
        }
    }
}

const fn fault_sentinel(ret: AbiTy) -> &'static str {
    match ret {
        AbiTy::Void => "return;",
        AbiTy::Float => "return 0.0;",
        AbiTy::Bool => "return false;",
        AbiTy::Text => "return NULL;",
        AbiTy::Int | AbiTy::IntList | AbiTy::FloatList => "return 0;",
    }
}

fn emit_wrapper_args(out: &mut String, f: &PirFn, params: &[(String, AbiTy)]) {
    if params.is_empty() {
        let _ = writeln!(out, "        _ret = prpl_fn_{}(NULL, 0, NULL);", f.name);
        return;
    }
    let _ = writeln!(out, "        prpl_val_t _argv[{}];", params.len());
    for (idx, (name, ty)) in params.iter().enumerate() {
        match ty {
            AbiTy::Int => {
                let _ = writeln!(out, "        _argv[{idx}] = pv_int({name});");
            }
            AbiTy::Float => {
                let _ = writeln!(out, "        _argv[{idx}] = pv_float({name});");
            }
            AbiTy::Bool => {
                let _ = writeln!(out, "        _argv[{idx}] = pv_bool({name});");
            }
            AbiTy::Text => {
                let _ = writeln!(
                    out,
                    "        _argv[{idx}] = pv_text({name} ? prpl_rt_strdup({name}) : \"\");"
                );
            }
            AbiTy::IntList | AbiTy::FloatList | AbiTy::Void => {}
        }
    }
    let _ = writeln!(
        out,
        "        _ret = prpl_fn_{}(NULL, {}, _argv);",
        f.name,
        params.len()
    );
}

fn emit_wrapper(out: &mut String, f: &PirFn, params: &[(String, AbiTy)], ret: AbiTy) {
    let plist = format_param_list(params, ret);
    let sentinel = fault_sentinel(ret);
    let _ = writeln!(
        out,
        "PRPL_EXPORT {} {}({plist}) {{",
        ret.c_ret_type(),
        f.name
    );
    out.push_str("    prpl_shared_clear_fault();\n");
    if matches!(ret, AbiTy::IntList) {
        out.push_str("    if (!out_ids) return 0;\n    *out_ids = NULL;\n");
    }
    let _ = writeln!(
        out,
        "    if (!prpl_try_init()) {{ prpl_shared_set_init_fault(); {sentinel} }}"
    );
    out.push_str("    prpl_arena_mark_t _mark = prpl_arena_save();\n");
    out.push_str("    prpl_mem_budget_t *_budget = g_prpl_mem;\n");
    out.push_str("    int _depth = g_prpl_otel_depth;\n");
    out.push_str("    prpl_unwind_frame_t _frame = {0};\n");
    out.push_str("    _frame.prev = g_prpl_unwind;\n");
    out.push_str("    prpl_enter_frame(&_frame);\n");
    out.push_str("    prpl_val_t _ret = pv_null();\n");
    out.push_str("    bool _ok_call = true;\n");
    out.push_str("    if (setjmp(_frame.jb) == 0) {\n");
    emit_wrapper_args(out, f, params);
    out.push_str("    } else {\n");
    out.push_str("        _ok_call = false;\n");
    out.push_str("        _ret = pv_null();\n");
    out.push_str("        prpl_shared_record_fault();\n");
    out.push_str("        g_prpl_in_fault = false;\n");
    out.push_str("        g_prpl_mem = _budget;\n");
    out.push_str("        g_prpl_otel_depth = _depth;\n");
    out.push_str("    }\n");
    out.push_str("    g_prpl_unwind = _frame.prev;\n");
    emit_wrapper_return(out, ret);
    out.push_str("}\n\n");
}

fn format_view_param_list(params: &[(String, AbiTy)], ret: AbiTy) -> String {
    let mut parts: Vec<String> = params
        .iter()
        .map(|(name, ty)| {
            let cty = ty.c_view_param_type();
            if cty.ends_with('*') {
                format!("{cty}{name}")
            } else {
                format!("{cty} {name}")
            }
        })
        .collect();
    match ret {
        AbiTy::Int => parts.push("int64_t *out_result".to_owned()),
        AbiTy::Float => parts.push("double *out_result".to_owned()),
        AbiTy::Bool => parts.push("bool *out_result".to_owned()),
        AbiTy::Text => parts.push("char **out_result".to_owned()),
        AbiTy::IntList | AbiTy::FloatList => {
            parts.push("prpl_view *out".to_owned());
            parts.push("uint64_t *out_len".to_owned());
        }
        AbiTy::Void => {}
    }
    if parts.is_empty() {
        return "void".to_owned();
    }
    parts.join(", ")
}

fn emit_view_validation(out: &mut String, params: &[(String, AbiTy)], ret: AbiTy) {
    let mut list_names = Vec::new();
    for (name, ty) in params {
        if ty.is_list() {
            let want_float = matches!(ty, AbiTy::FloatList);
            let _ = writeln!(
                out,
                "    _st = prpl_view_validate_input({name}, {want_float});\n    if (_st != PRPL_V1_OK) return _st;"
            );
            list_names.push(name.as_str());
        }
    }
    match ret {
        AbiTy::Int | AbiTy::Float | AbiTy::Bool | AbiTy::Text => {
            out.push_str("    if (!out_result) return PRPL_V1_INVALID;\n");
        }
        AbiTy::IntList | AbiTy::FloatList => {
            let want_float = matches!(ret, AbiTy::FloatList);
            out.push_str("    if (!out_len) return PRPL_V1_INVALID;\n");
            if list_names.is_empty() {
                let _ = writeln!(
                    out,
                    "    _st = prpl_view_validate_output(out, {want_float}, NULL, 0);"
                );
            } else {
                let joined = list_names.join(", ");
                let _ = writeln!(
                    out,
                    "    const prpl_view *_in_views[] = {{ {joined} }};\n    _st = prpl_view_validate_output(out, {want_float}, _in_views, {});",
                    list_names.len()
                );
            }
            out.push_str("    if (_st != PRPL_V1_OK) return _st;\n");
        }
        AbiTy::Void => {}
    }
}

fn emit_view_call_args(out: &mut String, f: &PirFn, params: &[(String, AbiTy)]) {
    if params.is_empty() {
        let _ = writeln!(out, "        _ret = prpl_fn_{}(NULL, 0, NULL);", f.name);
        return;
    }
    let _ = writeln!(out, "        prpl_val_t _argv[{}];", params.len());
    for (idx, (name, ty)) in params.iter().enumerate() {
        let conv = match ty {
            AbiTy::Int => format!("pv_int({name})"),
            AbiTy::Float => format!("pv_float({name})"),
            AbiTy::Bool => format!("pv_bool({name})"),
            AbiTy::Text => format!("pv_text({name} ? prpl_rt_strdup({name}) : \"\")"),
            AbiTy::IntList => format!("prpl_view_to_int_list({name})"),
            AbiTy::FloatList => format!("prpl_view_to_float_list({name})"),
            AbiTy::Void => "pv_null()".to_owned(),
        };
        let _ = writeln!(out, "        _argv[{idx}] = {conv};");
    }
    let _ = writeln!(
        out,
        "        _ret = prpl_fn_{}(NULL, {}, _argv);",
        f.name,
        params.len()
    );
}

fn emit_view_store_result(out: &mut String, ret: AbiTy) {
    match ret {
        AbiTy::Int => {
            out.push_str(
                "        if (_ret.tag == PV_INT) { *out_result = _ret.as.i; } else { _st = PRPL_V1_INVALID; }\n",
            );
        }
        AbiTy::Float => {
            out.push_str(
                "        if (_ret.tag == PV_FLOAT) { *out_result = _ret.as.f; } else if (_ret.tag == PV_INT) { *out_result = (double)_ret.as.i; } else { _st = PRPL_V1_INVALID; }\n",
            );
        }
        AbiTy::Bool => out.push_str("        *out_result = pv_truthy(_ret);\n"),
        AbiTy::Text => {
            out.push_str("        const char *_s = pv_to_str(_ret);\n");
            out.push_str("        size_t _n = strlen(_s);\n");
            out.push_str("        char *_copy = (char *)malloc(_n + 1u);\n");
            out.push_str("        if (_copy) { memcpy(_copy, _s, _n + 1u); *out_result = _copy; } else { _st = PRPL_V1_ALLOCATION; }\n");
        }
        AbiTy::IntList => {
            out.push_str("        _st = prpl_view_from_int_list(_ret, out, out_len);\n");
        }
        AbiTy::FloatList => {
            out.push_str("        _st = prpl_view_from_float_list(_ret, out, out_len);\n");
        }
        AbiTy::Void => out.push_str("        (void)_ret;\n"),
    }
}

fn emit_view_wrapper(
    c: &mut String,
    header: &mut String,
    f: &PirFn,
    params: &[(String, AbiTy)],
    ret: AbiTy,
) {
    let plist = format_view_param_list(params, ret);
    let sig = format!("prpl_status {}({plist})", f.name);
    let _ = writeln!(header, "{sig};");
    let _ = writeln!(c, "PRPL_EXPORT {sig} {{");
    c.push_str("    prpl_shared_clear_fault();\n");
    c.push_str("    prpl_status _st = PRPL_V1_OK;\n");
    emit_view_validation(c, params, ret);
    c.push_str(
        "    if (!prpl_try_init()) { prpl_shared_set_init_fault(); return PRPL_V1_FAULT; }\n",
    );
    c.push_str("    prpl_arena_mark_t _mark = prpl_arena_save();\n");
    c.push_str("    prpl_mem_budget_t *_budget = g_prpl_mem;\n");
    c.push_str("    int _depth = g_prpl_otel_depth;\n");
    c.push_str("    prpl_unwind_frame_t _frame = {0};\n");
    c.push_str("    _frame.prev = g_prpl_unwind;\n");
    c.push_str("    prpl_enter_frame(&_frame);\n");
    c.push_str("    prpl_val_t _ret = pv_null();\n");
    c.push_str("    if (setjmp(_frame.jb) == 0) {\n");
    emit_view_call_args(c, f, params);
    emit_view_store_result(c, ret);
    c.push_str("    } else {\n");
    c.push_str("        prpl_shared_record_fault();\n");
    c.push_str("        g_prpl_in_fault = false;\n");
    c.push_str("        g_prpl_mem = _budget;\n");
    c.push_str("        g_prpl_otel_depth = _depth;\n");
    c.push_str("        _st = prpl_last_status();\n");
    c.push_str("    }\n");
    c.push_str("    g_prpl_unwind = _frame.prev;\n");
    c.push_str("    prpl_arena_rewind(_mark);\n");
    c.push_str("    return _st;\n}\n\n");
}

fn emit_buffer_wrapper(c: &mut String, header: &mut String, f: &PirFn) {
    let [(_, param)] = f.params.as_slice() else {
        return;
    };
    if !matches!(AbiTy::from_ty(param), Some(AbiTy::IntList))
        || !matches!(AbiTy::from_ty(&f.ret), Some(AbiTy::IntList))
    {
        return;
    }
    let name = &f.name;
    let sig = format!("uint32_t prpl_v1_{name}(const prpl_buffer_v1 *input, prpl_buffer_v1 *out)");
    let _ = writeln!(header, "{sig};");
    let _ = writeln!(
        c,
        "PRPL_EXPORT {sig} {{ return prpl_buffer_call(prpl_fn_{name}, input, out); }}"
    );
}

/// Emit C11 shared-library source and matching `.h` C header for exported PRPL functions.
pub fn emit_shared_c_and_header(
    module: &PirModule,
    exported_names: &[String],
    header_guard: &str,
) -> Result<(String, String), SharedAbiError> {
    let mut c_out = crate::emit_val::emit_c11_library(module)?;
    c_out.push_str(include_str!("../c_src/shared_init.c"));

    let mut hdr = String::new();
    let _ = writeln!(hdr, "/* Auto-generated by `prpl build --shared`. */");
    let _ = writeln!(hdr, "#ifndef {header_guard}");
    let _ = writeln!(hdr, "#define {header_guard}\n");
    hdr.push_str("#include <stdbool.h>\n#include <stdint.h>\n\n");
    hdr.push_str("#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");
    hdr.push_str("void prpl_init(void);\n");
    hdr.push_str("void prpl_free(char *ptr);\n");
    hdr.push_str("uint32_t prpl_last_status(void);\n");
    hdr.push_str("const char *prpl_last_fault_code(void);\n");
    hdr.push_str("const char *prpl_last_error(void);\n");
    hdr.push_str("int64_t prpl_live_bytes(void);\n");
    let buffers = include_str!("../c_src/shared_buffer.h");
    hdr.push_str(buffers);
    c_out.push_str(buffers);
    c_out.push_str(include_str!("../c_src/shared_buffer.c"));
    c_out.push_str(include_str!("../c_src/shared_call.c"));
    c_out.push_str(include_str!("../c_src/shared_arrow.c"));
    if module.imports.iter().any(|(path, _)| path == "std/bpe") {
        let bpe = include_str!("../c_src/shared_bpe.h");
        hdr.push_str(bpe);
        c_out.push_str(bpe);
        c_out.push_str(include_str!("../c_src/shared_bpe.c"));
    }

    let use_all = exported_names.is_empty();
    for f in &module.functions {
        if f.name == "main" || f.name.starts_with("__") {
            continue;
        }
        if !use_all && !exported_names.iter().any(|n| n == &f.name) {
            continue;
        }
        let (params, ret) = resolve_export_sig(f)?;
        emit_buffer_wrapper(&mut c_out, &mut hdr, f);
        if let Some((scalar_params, scalar_ret)) = c_sig(f) {
            emit_wrapper(&mut c_out, f, &scalar_params, scalar_ret);
            let _ = writeln!(
                hdr,
                "{} {}({});",
                scalar_ret.c_ret_type(),
                f.name,
                format_param_list(&scalar_params, scalar_ret)
            );
        } else {
            emit_view_wrapper(&mut c_out, &mut hdr, f, &params, ret);
        }
    }
    hdr.push_str("\n#ifdef __cplusplus\n}\n#endif\n\n");
    let _ = writeln!(hdr, "#endif /* {header_guard} */");
    Ok((c_out, hdr))
}

/// Compile emitted shared-library C11 source into a native `.so` / `.dylib`.
pub fn compile_c11_to_shared(c_source: &str, out_lib: &Path) -> Result<(), SharedAbiError> {
    let dir = tempfile::tempdir().map_err(|e| SharedAbiError::Io(e.to_string()))?;
    let c_file = dir.path().join("prpl_shared.c");
    std::fs::write(&c_file, c_source).map_err(|e| SharedAbiError::Io(e.to_string()))?;
    if let Some(parent) = out_lib.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| SharedAbiError::Io(e.to_string()))?;
    }
    let stage = tempfile::tempdir_in(crate::cas_cache::output_directory(out_lib))
        .map_err(|e| SharedAbiError::Io(e.to_string()))?;
    let binary = stage.path().join("library");
    let cc = "cc";
    let mut cmd = Command::new(cc);
    cmd.args([
        "-shared",
        "-fPIC",
        "-O3",
        "-std=c11",
        "-fstack-protector-strong",
        "-Wno-unused-function",
        "-Wno-unused-variable",
        "-Wno-unused-parameter",
    ]);
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        cmd.arg("-D_FORTIFY_SOURCE=2");
    }
    if cfg!(target_os = "linux") {
        cmd.args([
            "-ftrivial-auto-var-init=zero",
            "-fstack-clash-protection",
            "-Wl,-z,relro,-z,now",
            "-Wl,-z,noexecstack",
            "-Wl,--build-id=none",
        ]);
    }
    cmd.arg(&c_file)
        .arg("-o")
        .arg(&binary)
        .args(["-lm", "-lpthread"]);
    let out = cmd
        .output()
        .map_err(|e| SharedAbiError::Compile(format!("failed to launch {cc}: {e}")))?;
    if !out.status.success() {
        return Err(SharedAbiError::Compile(
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ));
    }
    crate::cross::publish_binary(&binary, out_lib, None).map_err(SharedAbiError::Io)
}
