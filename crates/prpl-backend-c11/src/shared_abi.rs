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
    /// Failed to write temporary C source file.
    Io(String),
    /// C compiler failed to link the shared library.
    Compile(String),
}

impl std::fmt::Display for SharedAbiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Emit(msg) => write!(f, "C11 shared emit failed: {msg}"),
            Self::Io(msg) => write!(f, "shared build I/O failed: {msg}"),
            Self::Compile(msg) => write!(f, "shared library link failed: {msg}"),
        }
    }
}

#[derive(Clone, Copy)]
enum AbiTy {
    Int,
    Float,
    Bool,
    Text,
    IntList,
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
            Ty::Void => Some(Self::Void),
            _ => None,
        }
    }

    const fn c_param_type(self) -> &'static str {
        match self {
            Self::Int => "int64_t",
            Self::Float => "double",
            Self::Bool => "bool",
            Self::Text => "const char *",
            Self::IntList => "const int32_t *",
            Self::Void => "void",
        }
    }

    const fn c_ret_type(self) -> &'static str {
        match self {
            Self::Int | Self::IntList => "int64_t",
            Self::Float => "double",
            Self::Bool => "bool",
            Self::Text => "char *",
            Self::Void => "void",
        }
    }
}

fn c_sig(f: &PirFn) -> Option<(Vec<(String, AbiTy)>, AbiTy)> {
    let mut params = Vec::with_capacity(f.params.len());
    for (name, ty) in &f.params {
        let abi = AbiTy::from_ty(ty)?;
        if matches!(abi, AbiTy::Void | AbiTy::IntList) {
            return None;
        }
        params.push((name.clone(), abi));
    }
    let ret = AbiTy::from_ty(&f.ret)?;
    Some((params, ret))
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

fn emit_wrapper(out: &mut String, f: &PirFn, params: &[(String, AbiTy)], ret: AbiTy) {
    let plist = format_param_list(params, ret);
    let _ = writeln!(
        out,
        "PRPL_EXPORT {} {}({plist}) {{",
        ret.c_ret_type(),
        f.name
    );
    out.push_str("    prpl_init();\n");
    if params.is_empty() {
        let _ = writeln!(
            out,
            "    prpl_val_t _ret = prpl_fn_{}(NULL, 0, NULL);",
            f.name
        );
    } else {
        let _ = writeln!(out, "    prpl_val_t _argv[{}];", params.len());
        for (idx, (name, ty)) in params.iter().enumerate() {
            match ty {
                AbiTy::Int => {
                    let _ = writeln!(out, "    _argv[{idx}] = pv_int({name});");
                }
                AbiTy::Float => {
                    let _ = writeln!(out, "    _argv[{idx}] = pv_float({name});");
                }
                AbiTy::Bool => {
                    let _ = writeln!(out, "    _argv[{idx}] = pv_bool({name});");
                }
                AbiTy::Text => {
                    let _ = writeln!(
                        out,
                        "    _argv[{idx}] = pv_text({name} ? prpl_rt_strdup({name}) : \"\");"
                    );
                }
                AbiTy::IntList | AbiTy::Void => {}
            }
        }
        let _ = writeln!(
            out,
            "    prpl_val_t _ret = prpl_fn_{}(NULL, {}, _argv);",
            f.name,
            params.len()
        );
    }
    match ret {
        AbiTy::Int => out.push_str("    return _ret.tag == PV_INT ? _ret.as.i : 0;\n"),
        AbiTy::Float => out.push_str("    return _ret.tag == PV_FLOAT ? _ret.as.f : 0.0;\n"),
        AbiTy::Bool => out.push_str("    return pv_truthy(_ret);\n"),
        AbiTy::Text => {
            out.push_str("    const char *_s = pv_to_str(_ret);\n");
            out.push_str("    size_t _n = strlen(_s);\n");
            out.push_str("    char *_copy = (char *)malloc(_n + 1u);\n");
            out.push_str("    if (_copy) memcpy(_copy, _s, _n + 1u);\n");
            out.push_str("    return _copy;\n");
        }
        AbiTy::IntList => {
            out.push_str("    if (_ret.tag != PV_LIST || !_ret.as.list) { if (out_ids) *out_ids = NULL; return 0; }\n");
            out.push_str("    int64_t _n = _ret.as.list->len;\n");
            out.push_str("    int32_t *_buf = _n > 0 ? (int32_t *)malloc((size_t)_n * sizeof(int32_t)) : NULL;\n");
            out.push_str("    if (_buf) { for (int64_t _i = 0; _i < _n; _i++) { prpl_val_t _v = pv_coll_item(_ret.as.list, _i); _buf[_i] = _v.tag == PV_INT ? (int32_t)_v.as.i : 0; } }\n");
            out.push_str("    if (out_ids) *out_ids = _buf;\n");
            out.push_str("    return _buf ? _n : 0;\n");
        }
        AbiTy::Void => out.push_str("    (void)_ret;\n"),
    }
    out.push_str("}\n\n");
}

/// Emit C11 shared-library source and matching `.h` C header for exported PRPL functions.
pub fn emit_shared_c_and_header(
    module: &PirModule,
    exported_names: &[String],
    header_guard: &str,
) -> Result<(String, String), SharedAbiError> {
    let mut c_out = crate::emit_val::emit_c11_library(module)?;
    c_out.push_str(
        "\n#if defined(_WIN32)\n#define PRPL_EXPORT __declspec(dllexport)\n#else\n#define PRPL_EXPORT __attribute__((visibility(\"default\")))\n#endif\n#include <stdatomic.h>\n\nstatic _Atomic int g_prpl_shared_inited = 0;\n\nPRPL_EXPORT void prpl_init(void) {\n    if (atomic_exchange(&g_prpl_shared_inited, 1) != 0)\n        return;\n    char *_arg0 = (char *)\"prpl_shared\";\n    char *_argv[2] = {_arg0, NULL};\n    (void)prpl_lib_main_init(1, _argv);\n}\n\nPRPL_EXPORT void prpl_free(char *ptr) {\n    free(ptr);\n}\n\n",
    );

    let mut hdr = String::new();
    let _ = writeln!(hdr, "/* Auto-generated by `prpl build --shared`. */");
    let _ = writeln!(hdr, "#ifndef {header_guard}");
    let _ = writeln!(hdr, "#define {header_guard}\n");
    hdr.push_str("#include <stdbool.h>\n#include <stdint.h>\n\n");
    hdr.push_str("#ifdef __cplusplus\nextern \"C\" {\n#endif\n\n");
    hdr.push_str("void prpl_init(void);\n");
    hdr.push_str("void prpl_free(char *ptr);\n");

    let use_all = exported_names.is_empty();
    for f in &module.functions {
        if f.name == "main" || f.name.starts_with("__") {
            continue;
        }
        if !use_all && !exported_names.iter().any(|n| n == &f.name) {
            continue;
        }
        if let Some((params, ret)) = c_sig(f) {
            emit_wrapper(&mut c_out, f, &params, ret);
            let _ = writeln!(
                hdr,
                "{} {}({});",
                ret.c_ret_type(),
                f.name,
                format_param_list(&params, ret)
            );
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
    let cc = "cc";
    let mut cmd = Command::new(cc);
    cmd.args([
        "-shared",
        "-fPIC",
        "-O3",
        "-std=c11",
        "-Wno-unused-function",
        "-Wno-unused-variable",
        "-Wno-unused-parameter",
    ])
    .arg(&c_file)
    .arg("-o")
    .arg(out_lib)
    .args(["-lm", "-lpthread"]);
    let out = cmd
        .output()
        .map_err(|e| SharedAbiError::Compile(format!("failed to launch {cc}: {e}")))?;
    if !out.status.success() {
        return Err(SharedAbiError::Compile(
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ));
    }
    Ok(())
}
