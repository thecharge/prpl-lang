//! Portable strict ISO C11 backend adapter, stackless state-machine emitter,
//! and MIT `zig cc` cross-compilation driver (`Tasks 6.6–6.8`).

pub mod c_runtime;
pub mod c_runtime_std;
pub mod container;
pub mod cross;
pub mod embedded;
pub mod emit_coro;
pub mod emit_val;
pub mod emit_val_ext;
pub mod statemachine;

pub use container::{
    ContainerBundleReport, build_rootless_container_bundle,
    build_rootless_container_bundle_with_caps, linux_sandbox_constructor_c,
};
pub use cross::{BuildOptions, CrossTarget, build_compiler_args, compile_c11_with_options};
pub use embedded::{
    EMBEDDED_C_HEADER, EmbeddedArch, EmbeddedBuildReport, check_embedded_subset,
    compile_embedded_object, emit_embedded_c11,
};
pub use statemachine::{STATE_MACHINE_RUNTIME, emit_may_wait_fn};

use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_check::{FieldInfo, RecordSchema, Ty, WaitKind};
use prpl_pir::{
    PirBuildMeta, PirExpr, PirExternFn, PirFn, PirModule, PirPrintPart, PirStmt, PirTest,
    pir_verify,
};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use std::fmt::Write as _;
use std::path::Path;

/// ISO C11 backend adapter targeting native and embedded CPUs via `zig cc`.
#[derive(Debug, Default, Clone, Copy)]
pub struct C11Backend;

impl BackendAdapter for C11Backend {
    fn name(&self) -> &'static str {
        "c11"
    }

    fn capabilities(&self) -> TargetCapabilities {
        TargetCapabilities::empty()
            .with(TargetCap::Threads)
            .with(TargetCap::Heap)
            .with(TargetCap::Spill)
    }

    fn emit(&self, module: &PirModule) -> Result<String, String> {
        emit_c11(module, None)
    }
}

/// Emit strict ISO C11 for either the main entry point (`test_index = None`)
/// or a single `test` block (`test_index = Some(i)`).
pub fn emit_c11(module: &PirModule, test_index: Option<usize>) -> Result<String, String> {
    emit_c11_internal(module, test_index, false)
}

/// Emit strict ISO C11 with single-compile `PRPL_MUTANT_ID` schemata switches (`Task 6.4`).
pub fn emit_c11_with_schemata(
    module: &PirModule,
    test_index: Option<usize>,
) -> Result<String, String> {
    emit_c11_internal(module, test_index, true)
}

fn emit_c11_internal(
    module: &PirModule,
    test_index: Option<usize>,
    enable_schemata: bool,
) -> Result<String, String> {
    pir_verify(module)?;
    let needs_val = emit_val::needs_value_emitter(module, test_index);
    if !enable_schemata && needs_val {
        return emit_val::emit_sync_val_module(module, test_index);
    }
    if enable_schemata && needs_val {
        return Err(
            "emit_c11_with_schemata does not support value-runtime expressions; lower via value backend"
                .into(),
        );
    }
    let mut out = String::with_capacity(4096);
    out.push_str(C11_PREAMBLE);
    emit_build_meta(&mut out, &module.build_meta);
    if enable_schemata {
        out.push_str(SCHEMATA_RUNTIME);
    }
    if module
        .functions
        .iter()
        .any(|f| f.wait_kind == WaitKind::MayWait)
    {
        out.push_str(STATE_MACHINE_RUNTIME);
    }

    for ex in &module.externs {
        emit_extern_proto(&mut out, ex);
    }

    for schema in module.records.values() {
        let packed = module.packed_records.contains(&schema.name);
        let align = module.record_aligns.get(&schema.name).copied();
        emit_record_struct(&mut out, schema, packed, align);
        emit_csv_loader(&mut out, schema);
    }

    let mut mutant_id = 1u32;
    for func in &module.functions {
        if func.wait_kind == WaitKind::MayWait {
            emit_may_wait_fn(&mut out, func);
        } else if enable_schemata {
            emit_fn_decl_schemata(&mut out, func, &mut mutant_id);
        } else {
            emit_fn_decl(&mut out, func);
        }
    }

    out.push_str("int main(void) {\n");
    if let Some(idx) = test_index {
        let t: &PirTest = module
            .tests
            .get(idx)
            .ok_or_else(|| format!("test index {idx} out of range"))?;
        emit_block_with_defers(&mut out, &t.body, 1, &Ty::Int);
    } else {
        emit_block_with_defers(&mut out, &module.main_stmts, 1, &Ty::Int);
    }
    out.push_str("    return 0;\n}\n");
    Ok(out)
}

/// Compile emitted ISO C11 source to a native binary using `zig cc` (MIT),
/// falling back to host `gcc` only if `zig` is not on `PATH`.
pub fn compile_c11_to_binary(c_source: &str, out_bin: &Path) -> Result<(), String> {
    compile_c11_with_options(c_source, out_bin, &BuildOptions::default())
}

pub(crate) fn emit_build_meta(out: &mut String, meta: &PirBuildMeta) {
    let _ = writeln!(
        out,
        "const char *const PRPL_META_VERSION = \"{}\";",
        escape_c_str(&meta.version)
    );
    let _ = writeln!(
        out,
        "const char *const PRPL_META_GIT_REV = \"{}\";",
        escape_c_str(&meta.git_rev)
    );
    let _ = writeln!(
        out,
        "const char *const PRPL_META_LOCK_SHA256 = \"{}\";\n",
        escape_c_str(&meta.lock_sha256)
    );
}

pub(crate) fn emit_extern_proto(out: &mut String, ex: &PirExternFn) {
    let params = if ex.params.is_empty() {
        "void".to_owned()
    } else {
        ex.params
            .iter()
            .map(|(n, ty)| format!("{} {n}", c_type(ty)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(out, "extern {} {}({params});\n", c_type(&ex.ret), ex.name);
}

const SCHEMATA_RUNTIME: &str = r#"static int64_t prpl_active_mutant_id(void) {
    const char *env = getenv("PRPL_MUTANT_ID");
    return env ? strtoll(env, NULL, 10) : 0;
}

"#;

pub(crate) const C11_PREAMBLE: &str = r#"/* Generated by PRPL C11 Backend (strict ISO C11, MIT) */
#if !defined(PRPL_WASM_FREESTANDING) && !defined(PRPL_EMBEDDED_NO_STD)
#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#elif !defined(_POSIX_C_SOURCE) && !defined(_GNU_SOURCE) && (defined(__unix__) || defined(__APPLE__))
#define _POSIX_C_SOURCE 200809L
#endif
#include <inttypes.h>
#include <limits.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if defined(__unix__) || defined(__APPLE__)
#include <errno.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#endif
#endif /* PRPL_HOSTED_INCLUDES_END */

static void (*g_prpl_fault_hook)(const char *code, const char *msg, int line) = NULL;

static void prpl_fault(const char *code, const char *msg, int line) {
    if (g_prpl_fault_hook) {
        g_prpl_fault_hook(code, msg, line);
        return;
    }
    fprintf(stderr, "%s: %s (line %d)\n", code, msg, line);
    exit(2);
}

static int64_t prpl_neg_i64(int64_t a, int line) {
    if (a == INT64_MIN) {
        prpl_fault("F002", "whole-number overflow", line);
        return 0;
    }
    return -a;
}

static int64_t prpl_abs_i64(int64_t a, int line) {
    if (a == INT64_MIN) {
        prpl_fault("F002", "whole-number overflow", line);
        return 0;
    }
    return a < 0 ? -a : a;
}

static int64_t prpl_add_i64(int64_t a, int64_t b, int line) {
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) {
        prpl_fault("F002", "whole-number overflow", line);
    }
    return a + b;
}

static int64_t prpl_sub_i64(int64_t a, int64_t b, int line) {
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) {
        prpl_fault("F002", "whole-number overflow", line);
    }
    return a - b;
}

static int64_t prpl_mul_i64(int64_t a, int64_t b, int line) {
    if (a > 0 && b > 0 && a > INT64_MAX / b) prpl_fault("F002", "whole-number overflow", line);
    if (a > 0 && b < 0 && b < INT64_MIN / a) prpl_fault("F002", "whole-number overflow", line);
    if (a < 0 && b > 0 && a < INT64_MIN / b) prpl_fault("F002", "whole-number overflow", line);
    if (a < 0 && b < 0 && a < INT64_MAX / b) prpl_fault("F002", "whole-number overflow", line);
    return a * b;
}

static int64_t prpl_div_i64(int64_t a, int64_t b, int line) {
    if (b == 0) prpl_fault("F004", "division by zero", line);
    if (a == INT64_MIN && b == -1) prpl_fault("F002", "whole-number overflow", line);
    return a / b;
}

static int64_t prpl_rem_i64(int64_t a, int64_t b, int line) {
    if (b == 0) prpl_fault("F004", "division by zero", line);
    if (a == INT64_MIN && b == -1) return 0;
    return a % b;
}

static int64_t prpl_pow_i64(int64_t base, int64_t exp, int line) {
    if (exp < 0) prpl_fault("F002", "negative integer exponent", line);
    int64_t acc = 1;
    while (exp > 0) {
        if ((exp & 1) != 0) acc = prpl_mul_i64(acc, base, line);
        exp >>= 1;
        if (exp > 0) base = prpl_mul_i64(base, base, line);
    }
    return acc;
}

static int64_t prpl_check_idx(int64_t idx, int64_t len, int line) {
    if (idx < 0 || idx >= len) {
        prpl_fault("F003", "index out of bounds", line);
    }
    return idx;
}

static size_t prpl_utf8_len(const char *s) {
    size_t count = 0;
    for (const unsigned char *p = (const unsigned char *)s; *p != '\0'; ++p) {
        if ((*p & 0xC0u) != 0x80u) count++;
    }
    return count;
}

static char *prpl_strdup(const char *s) {
    size_t n = strlen(s);
    char *copy = (char *)malloc(n + 1);
    if (!copy) prpl_fault("F008", "out of memory", 0);
    memcpy(copy, s, n + 1);
    return copy;
}

static void prpl_chomp(char *s) {
    size_t n = strlen(s);
    while (n > 0 && (s[n - 1] == '\n' || s[n - 1] == '\r')) {
        s[--n] = '\0';
    }
}

"#;

pub(crate) fn c_type(ty: &Ty) -> String {
    match ty {
        Ty::Int => "int64_t".into(),
        Ty::Float => "double".into(),
        Ty::Text => "const char *".into(),
        Ty::Bool => "bool".into(),
        Ty::Void | Ty::Data | Ty::Unknown => "void".into(),
        Ty::Record(name) => format!("prpl_rec_{name}"),
        Ty::List(elem) => match elem.as_ref() {
            Ty::Record(name) => format!("prpl_list_{name}"),
            _ => "int64_t".into(),
        },
        Ty::Result(ok) => c_type(ok),
    }
}

fn emit_record_struct(out: &mut String, schema: &RecordSchema, packed: bool, align: Option<usize>) {
    let prefix = if packed {
        format!(
            "typedef struct __attribute__((packed)) prpl_rec_{} {{",
            schema.name
        )
    } else {
        format!("typedef struct prpl_rec_{} {{", schema.name)
    };
    let _ = writeln!(out, "{prefix}");
    for (idx, f) in schema.fields.iter().enumerate() {
        if idx == 0
            && let Some(al) = align
        {
            let _ = writeln!(out, "    _Alignas({al}) {} {};", c_type(&f.ty), f.name);
        } else {
            let _ = writeln!(out, "    {} {};", c_type(&f.ty), f.name);
        }
    }
    let _ = writeln!(out, "}} prpl_rec_{};\n", schema.name);

    let _ = writeln!(
        out,
        "typedef struct prpl_list_{0} {{\n    prpl_rec_{0} *items;\n    int64_t len;\n    int64_t cap;\n}} prpl_list_{0};\n",
        schema.name
    );
}

fn emit_csv_loader(out: &mut String, schema: &RecordSchema) {
    let name = &schema.name;
    let field_count = schema.fields.len();
    let _ = writeln!(
        out,
        "static bool prpl_load_csv_{name}(const char *path, prpl_list_{name} *out) {{"
    );
    out.push_str(
        "    out->items = NULL; out->len = 0; out->cap = 0;\n\
         #ifdef PRPL_WASM_NO_FS\n\
         \x20   (void)path; return false;\n\
         #else\n\
         \x20   FILE *fp = fopen(path, \"r\");\n\
         \x20   if (!fp) return false;\n\
         \x20   char buf[4096];\n\
         \x20   if (!fgets(buf, (int)sizeof(buf), fp)) { fclose(fp); return false; }\n\
         \x20   prpl_chomp(buf);\n",
    );
    let _ = writeln!(out, "    int col_idx[{field_count}];");
    let _ = writeln!(
        out,
        "    for (int i = 0; i < {field_count}; ++i) col_idx[i] = -1;"
    );
    out.push_str("    int c = 0;\n    char *tok = buf;\n    while (tok) {\n");
    out.push_str("        char *comma = strchr(tok, ',');\n        if (comma) *comma = '\\0';\n");
    for (idx, f) in schema.fields.iter().enumerate() {
        let _ = writeln!(
            out,
            "        if (strcmp(tok, \"{}\") == 0) col_idx[{idx}] = c;",
            f.name
        );
    }
    out.push_str("        tok = comma ? comma + 1 : NULL;\n        c++;\n    }\n");

    out.push_str(
        "    while (fgets(buf, (int)sizeof(buf), fp)) {\n\
         \x20       prpl_chomp(buf);\n\
         \x20       if (buf[0] == '\\0') continue;\n\
         \x20       const char *cols[64];\n\
         \x20       int ncol = 0;\n\
         \x20       char *p = buf;\n\
         \x20       while (p && ncol < 64) {\n\
         \x20           char *comma = strchr(p, ',');\n\
         \x20           if (comma) *comma = '\\0';\n\
         \x20           cols[ncol++] = p;\n\
         \x20           p = comma ? comma + 1 : NULL;\n\
         \x20       }\n",
    );
    let _ = writeln!(out, "        prpl_rec_{name} row;");
    for (idx, f) in schema.fields.iter().enumerate() {
        emit_csv_field_parse(out, idx, f);
    }
    let _ = writeln!(
        out,
        "        if (out->len == out->cap) {{\n\
         \x20           int64_t ncap = out->cap == 0 ? 16 : out->cap * 2;\n\
         \x20           prpl_rec_{name} *nitems = (prpl_rec_{name} *)realloc(out->items, (size_t)ncap * sizeof(prpl_rec_{name}));\n\
         \x20           if (!nitems) {{ fclose(fp); return false; }}\n\
         \x20           out->items = nitems;\n\
         \x20           out->cap = ncap;\n\
         \x20       }}\n\
         \x20       out->items[out->len++] = row;\n\
         \x20   }}\n\
         \x20   fclose(fp);\n\
         \x20   return true;\n\
         #endif\n}}\n"
    );
}

fn emit_csv_field_parse(out: &mut String, idx: usize, f: &FieldInfo) {
    let fname = &f.name;
    match f.ty {
        Ty::Text => {
            if let Some(def) = &f.default_text {
                let esc = escape_c_str(def);
                let _ = writeln!(
                    out,
                    "        const char *raw_{idx} = (col_idx[{idx}] >= 0 && col_idx[{idx}] < ncol && cols[col_idx[{idx}]][0] != '\\0') ? cols[col_idx[{idx}]] : \"{esc}\";"
                );
            } else {
                let _ = writeln!(
                    out,
                    "        if (col_idx[{idx}] < 0 || col_idx[{idx}] >= ncol) {{ fclose(fp); return false; }}\n\
                     \x20       const char *raw_{idx} = cols[col_idx[{idx}]];"
                );
            }
            if let Some(lo) = f.min_bound {
                let _ = writeln!(
                    out,
                    "        if ((int64_t)prpl_utf8_len(raw_{idx}) < {lo}) {{ fclose(fp); return false; }}"
                );
            }
            if let Some(hi) = f.max_bound {
                let _ = writeln!(
                    out,
                    "        if ((int64_t)prpl_utf8_len(raw_{idx}) > {hi}) {{ fclose(fp); return false; }}"
                );
            }
            let _ = writeln!(out, "        row.{fname} = prpl_strdup(raw_{idx});");
        }
        Ty::Int => {
            if let Some(def) = f.default_int {
                let _ = writeln!(
                    out,
                    "        int64_t val_{idx} = {def};\n\
                     \x20       if (col_idx[{idx}] >= 0 && col_idx[{idx}] < ncol && cols[col_idx[{idx}]][0] != '\\0') {{\n\
                     \x20           char *endp = NULL;\n\
                     \x20           val_{idx} = strtoll(cols[col_idx[{idx}]], &endp, 10);\n\
                     \x20           if (!endp || *endp != '\\0') {{ fclose(fp); return false; }}\n\
                     \x20       }}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "        if (col_idx[{idx}] < 0 || col_idx[{idx}] >= ncol) {{ fclose(fp); return false; }}\n\
                     \x20       char *endp_{idx} = NULL;\n\
                     \x20       int64_t val_{idx} = strtoll(cols[col_idx[{idx}]], &endp_{idx}, 10);\n\
                     \x20       if (!endp_{idx} || *endp_{idx} != '\\0' || cols[col_idx[{idx}]][0] == '\\0') {{ fclose(fp); return false; }}"
                );
            }
            if let Some(lo) = f.min_bound {
                let _ = writeln!(
                    out,
                    "        if (val_{idx} < {lo}) {{ fclose(fp); return false; }}"
                );
            }
            if let Some(hi) = f.max_bound {
                let _ = writeln!(
                    out,
                    "        if (val_{idx} > {hi}) {{ fclose(fp); return false; }}"
                );
            }
            let _ = writeln!(out, "        row.{fname} = val_{idx};");
        }
        _ => {
            let _ = writeln!(out, "        row.{fname} = 0;");
        }
    }
}

fn emit_fn_decl(out: &mut String, func: &PirFn) {
    let ret = c_type(&func.ret);
    let params = if func.params.is_empty() {
        "void".to_owned()
    } else {
        func.params
            .iter()
            .map(|(n, t)| format!("{} prpl_v_{n}", c_type(t)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(out, "static {ret} prpl_fn_{}({params}) {{", func.name);
    emit_block_with_defers(out, &func.body, 1, &func.ret);
    out.push_str("}\n\n");
}

fn emit_fn_decl_schemata(out: &mut String, func: &PirFn, mutant_id: &mut u32) {
    let ret = c_type(&func.ret);
    let params = if func.params.is_empty() {
        "void".to_owned()
    } else {
        func.params
            .iter()
            .map(|(n, t)| format!("{} prpl_v_{n}", c_type(t)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(out, "static {ret} prpl_fn_{}({params}) {{", func.name);
    for stmt in &func.body {
        emit_stmt_schemata(out, stmt, 1, mutant_id);
    }
    out.push_str("}\n\n");
}

fn emit_stmt_schemata(out: &mut String, stmt: &PirStmt, indent: usize, mutant_id: &mut u32) {
    let pad = "    ".repeat(indent);
    match stmt {
        PirStmt::Return(Some(e)) => {
            let _ = writeln!(out, "{pad}return {};", emit_expr_schemata(e, mutant_id));
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            let _ = writeln!(out, "{pad}if ({}) {{", emit_expr_schemata(cond, mutant_id));
            for s in then_body {
                emit_stmt_schemata(out, s, indent + 1, mutant_id);
            }
            if else_body.is_empty() {
                let _ = writeln!(out, "{pad}}}");
            } else {
                let _ = writeln!(out, "{pad}}} else {{");
                for s in else_body {
                    emit_stmt_schemata(out, s, indent + 1, mutant_id);
                }
                let _ = writeln!(out, "{pad}}}");
            }
        }
        other => emit_stmt(out, other, indent),
    }
}

fn emit_expr_schemata(expr: &PirExpr, mutant_id: &mut u32) -> String {
    if let PirExpr::Binary {
        op,
        left,
        right,
        ty,
    } = expr
    {
        let l = emit_expr_schemata(left, mutant_id);
        let r = emit_expr_schemata(right, mutant_id);
        let id = *mutant_id;
        *mutant_id += 1;
        if *ty == Ty::Int {
            return match op {
                BinOp::Add => format!(
                    "(prpl_active_mutant_id() == {id} ? prpl_sub_i64({l}, {r}, 0) : prpl_add_i64({l}, {r}, 0))"
                ),
                BinOp::Sub => format!(
                    "(prpl_active_mutant_id() == {id} ? prpl_add_i64({l}, {r}, 0) : prpl_sub_i64({l}, {r}, 0))"
                ),
                _ => emit_expr(expr),
            };
        }
        if *op == BinOp::Eq {
            return format!(
                "(prpl_active_mutant_id() == {id} ? (({l}) != ({r})) : (({l}) == ({r})))"
            );
        }
    }
    emit_expr(expr)
}

fn emit_block_with_defers(out: &mut String, stmts: &[PirStmt], indent: usize, ret_ty: &Ty) {
    emit_block_with_outer_defers(out, stmts, indent, ret_ty, &[]);
}

fn emit_block_with_outer_defers(
    out: &mut String,
    stmts: &[PirStmt],
    indent: usize,
    ret_ty: &Ty,
    outer_defers: &[&PirExpr],
) {
    let mut defers: Vec<&PirExpr> = outer_defers.to_vec();
    let mut local_defers: Vec<&PirExpr> = Vec::new();
    let pad = "    ".repeat(indent);
    for stmt in stmts {
        match stmt {
            PirStmt::Defer(e) => {
                defers.push(e);
                local_defers.push(e);
            }
            PirStmt::Return(val) => {
                if let Some(e) = val {
                    if defers.is_empty() {
                        let _ = writeln!(out, "{pad}return {};", emit_expr(e));
                    } else {
                        let _ = writeln!(
                            out,
                            "{pad}{} _prpl_ret = ({});",
                            c_type(ret_ty),
                            emit_expr(e)
                        );
                        emit_defer_calls(out, &pad, &defers);
                        let _ = writeln!(out, "{pad}return _prpl_ret;");
                    }
                } else {
                    emit_defer_calls(out, &pad, &defers);
                    let _ = writeln!(out, "{pad}return;");
                }
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => emit_if_with_defers(
                out, &pad, cond, then_body, else_body, indent, ret_ty, &defers,
            ),
            other => emit_stmt(out, other, indent),
        }
    }
    if !stmts.iter().any(|s| matches!(s, PirStmt::Return(_))) {
        emit_defer_calls(out, &pad, &local_defers);
    }
}

fn emit_defer_calls(out: &mut String, pad: &str, defers: &[&PirExpr]) {
    for expr in defers.iter().rev() {
        if let PirExpr::Call { callee, args, .. } = expr
            && callee == "print"
            && let Some(PirExpr::Text(s)) = args.first()
        {
            let _ = writeln!(out, "{pad}puts(\"{}\");", escape_c_str(s));
        } else {
            let _ = writeln!(out, "{pad}(void)({});", emit_expr(expr));
        }
    }
}

fn emit_stmt(out: &mut String, stmt: &PirStmt, indent: usize) {
    let pad = "    ".repeat(indent);
    match stmt {
        PirStmt::Let { name, ty, value } => {
            let _ = writeln!(
                out,
                "{pad}{} prpl_v_{name} = {};",
                c_type(ty),
                emit_expr(value)
            );
        }
        PirStmt::LoadCsv {
            var_name,
            record_name,
            path,
            exit_msg,
        } => emit_load_csv(out, &pad, var_name, record_name, path, exit_msg),
        PirStmt::Assign { name, op, value } => emit_assign(out, &pad, name, *op, value),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => emit_if(out, &pad, cond, then_body, else_body, indent),
        PirStmt::ForRange {
            var,
            start,
            end,
            body,
        }
        | PirStmt::CapFor {
            var,
            start,
            end,
            body,
            ..
        } => emit_for_range(out, &pad, var, start, end, body, indent),
        PirStmt::ForRecordList {
            var,
            record_name,
            list_var,
            body,
        } => emit_for_record_list(out, &pad, var, record_name, list_var, body, indent),
        PirStmt::While { cond, body } => {
            let _ = writeln!(out, "{pad}while ((bool)({})) {{", emit_expr(cond));
            emit_block_with_defers(out, body, indent + 1, &Ty::Int);
            let _ = writeln!(out, "{pad}}}");
        }
        PirStmt::Forever { body } => {
            let _ = writeln!(out, "{pad}for (;;) {{");
            emit_block_with_defers(out, body, indent + 1, &Ty::Int);
            let _ = writeln!(out, "{pad}}}");
        }
        PirStmt::Skip => {
            let _ = writeln!(out, "{pad}continue;");
        }
        PirStmt::Stop => {
            let _ = writeln!(out, "{pad}break;");
        }
        PirStmt::MemLimit { body, .. } => {
            let _ = writeln!(out, "{pad}{{");
            emit_block_with_defers(out, body, indent + 1, &Ty::Int);
            let _ = writeln!(out, "{pad}}}");
        }
        PirStmt::Defer(_) | PirStmt::Yield(_) => {}
        other => emit_control_stmt(out, &pad, other),
    }
}

fn emit_control_stmt(out: &mut String, pad: &str, stmt: &PirStmt) {
    match stmt {
        PirStmt::Return(val) => {
            if let Some(e) = val {
                let _ = writeln!(out, "{pad}return {};", emit_expr(e));
            } else {
                let _ = writeln!(out, "{pad}return;");
            }
        }
        PirStmt::Print(parts) => emit_print(out, pad, parts),
        PirStmt::Assert {
            cond,
            message,
            line,
        } => {
            let _ = writeln!(
                out,
                "{pad}if (!({})) prpl_fault(\"F001\", \"assert failed: {}\", {line});",
                emit_expr(cond),
                escape_c_str(message)
            );
        }
        PirStmt::Exit(msg) => {
            if let Some(m) = msg {
                let _ = writeln!(
                    out,
                    "{pad}fprintf(stderr, \"%s\\n\", \"{}\");",
                    escape_c_str(m)
                );
                let _ = writeln!(out, "{pad}exit(1);");
            } else {
                let _ = writeln!(out, "{pad}exit(0);");
            }
        }
        PirStmt::Expr(e) => {
            let _ = writeln!(out, "{pad}(void)({});", emit_expr(e));
        }
        _ => {}
    }
}

fn emit_load_csv(
    out: &mut String,
    pad: &str,
    var_name: &str,
    record_name: &str,
    path: &str,
    exit_msg: &str,
) {
    let _ = writeln!(out, "{pad}prpl_list_{record_name} prpl_v_{var_name};");
    let _ = writeln!(
        out,
        "{pad}if (!prpl_load_csv_{record_name}(\"{}\", &prpl_v_{var_name})) {{",
        escape_c_str(path)
    );
    let _ = writeln!(
        out,
        "{pad}    fprintf(stderr, \"%s\\n\", \"{}\");",
        escape_c_str(exit_msg)
    );
    let _ = writeln!(out, "{pad}    exit(1);");
    let _ = writeln!(out, "{pad}}}");
}

fn emit_assign(out: &mut String, pad: &str, name: &str, op: AssignOp, value: &PirExpr) {
    let rhs = emit_expr(value);
    match op {
        AssignOp::Set => {
            let _ = writeln!(out, "{pad}prpl_v_{name} = {rhs};");
        }
        AssignOp::Add => {
            let _ = writeln!(
                out,
                "{pad}prpl_v_{name} = prpl_add_i64(prpl_v_{name}, {rhs}, 0);"
            );
        }
        AssignOp::Sub => {
            let _ = writeln!(
                out,
                "{pad}prpl_v_{name} = prpl_sub_i64(prpl_v_{name}, {rhs}, 0);"
            );
        }
        AssignOp::Mul => {
            let _ = writeln!(
                out,
                "{pad}prpl_v_{name} = prpl_mul_i64(prpl_v_{name}, {rhs}, 0);"
            );
        }
        AssignOp::Div => {
            let _ = writeln!(
                out,
                "{pad}prpl_v_{name} = prpl_div_i64(prpl_v_{name}, {rhs}, 0);"
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_if_with_defers(
    out: &mut String,
    pad: &str,
    cond: &PirExpr,
    then_body: &[PirStmt],
    else_body: &[PirStmt],
    indent: usize,
    ret_ty: &Ty,
    outer_defers: &[&PirExpr],
) {
    let _ = writeln!(out, "{pad}if ((bool)({})) {{", emit_expr(cond));
    emit_block_with_outer_defers(out, then_body, indent + 1, ret_ty, outer_defers);
    if else_body.is_empty() {
        let _ = writeln!(out, "{pad}}}");
    } else {
        let _ = writeln!(out, "{pad}}} else {{");
        emit_block_with_outer_defers(out, else_body, indent + 1, ret_ty, outer_defers);
        let _ = writeln!(out, "{pad}}}");
    }
}

fn emit_if(
    out: &mut String,
    pad: &str,
    cond: &PirExpr,
    then_body: &[PirStmt],
    else_body: &[PirStmt],
    indent: usize,
) {
    emit_if_with_defers(out, pad, cond, then_body, else_body, indent, &Ty::Int, &[]);
}

fn emit_for_range(
    out: &mut String,
    pad: &str,
    var: &str,
    start: &PirExpr,
    end: &PirExpr,
    body: &[PirStmt],
    indent: usize,
) {
    let _ = writeln!(
        out,
        "{pad}for (int64_t prpl_v_{var} = {}; prpl_v_{var} < {}; prpl_v_{var} = prpl_add_i64(prpl_v_{var}, 1, 0)) {{",
        emit_expr(start),
        emit_expr(end)
    );
    for s in body {
        emit_stmt(out, s, indent + 1);
    }
    let _ = writeln!(out, "{pad}}}");
}

fn emit_for_record_list(
    out: &mut String,
    pad: &str,
    var: &str,
    record_name: &str,
    list_var: &str,
    body: &[PirStmt],
    indent: usize,
) {
    let _ = writeln!(
        out,
        "{pad}for (int64_t prpl_i_{var} = 0; prpl_i_{var} < prpl_v_{list_var}.len; ++prpl_i_{var}) {{"
    );
    let _ = writeln!(
        out,
        "{pad}    prpl_rec_{record_name} prpl_v_{var} = prpl_v_{list_var}.items[prpl_i_{var}];"
    );
    for s in body {
        emit_stmt(out, s, indent + 1);
    }
    let _ = writeln!(out, "{pad}}}");
}

fn emit_print(out: &mut String, pad: &str, parts: &[PirPrintPart]) {
    for part in parts {
        match part {
            PirPrintPart::Lit(s) => {
                let _ = writeln!(out, "{pad}fputs(\"{}\", stdout);", escape_c_str(s));
            }
            PirPrintPart::Expr(e, ty) => match ty {
                Ty::Text => {
                    let _ = writeln!(out, "{pad}fputs({}, stdout);", emit_expr(e));
                }
                Ty::Float => {
                    let _ = writeln!(out, "{pad}printf(\"%g\", {});", emit_expr(e));
                }
                Ty::Bool => {
                    let _ = writeln!(
                        out,
                        "{pad}fputs(({}) ? \"true\" : \"false\", stdout);",
                        emit_expr(e)
                    );
                }
                _ => {
                    let _ = writeln!(
                        out,
                        "{pad}printf(\"%\" PRId64, (int64_t)({}));",
                        emit_expr(e)
                    );
                }
            },
        }
    }
    let _ = writeln!(out, "{pad}putchar('\\n');");
}

fn emit_expr(expr: &PirExpr) -> String {
    emit_expr_with_prefix(expr, "prpl_v_")
}

pub(crate) fn emit_expr_with_prefix(expr: &PirExpr, var_prefix: &str) -> String {
    match expr {
        PirExpr::Int(v) => format!("INT64_C({v})"),
        PirExpr::Float(v) => format!("{v:?}"),
        PirExpr::Bool(b) => if *b { "true" } else { "false" }.into(),
        PirExpr::Text(s) => format!("\"{}\"", escape_c_str(s)),
        PirExpr::Var(name, _) => format!("{var_prefix}{name}"),
        PirExpr::Field { base, field, .. } => format!("{var_prefix}{base}.{field}"),
        PirExpr::ListLen(list_var) => format!("{var_prefix}{list_var}.len"),
        PirExpr::Unary { op, expr } => match op {
            UnaryOp::Neg => {
                let inner = emit_expr_with_prefix(expr, var_prefix);
                if matches!(
                    &**expr,
                    PirExpr::Float(_)
                        | PirExpr::Quantity { .. }
                        | PirExpr::Var(_, Ty::Float)
                        | PirExpr::Binary { ty: Ty::Float, .. }
                ) {
                    format!("(-({inner}))")
                } else {
                    format!("prpl_neg_i64(({inner}), 0)")
                }
            }
            UnaryOp::Not => format!("(!({}))", emit_expr_with_prefix(expr, var_prefix)),
        },
        PirExpr::Binary {
            op,
            left,
            right,
            ty,
        } => emit_binary_expr(*op, left, right, ty, var_prefix),
        PirExpr::Call { callee, args, .. } => emit_call_expr(callee, args, var_prefix),
        PirExpr::Index { base, index, .. } => format!(
            "{}.items[prpl_check_idx({}, {}.len, 0)]",
            emit_expr_with_prefix(base, var_prefix),
            emit_expr_with_prefix(index, var_prefix),
            emit_expr_with_prefix(base, var_prefix)
        ),
        PirExpr::OrElse { left, .. } => emit_expr_with_prefix(left, var_prefix),
        PirExpr::FieldExpr { base, field, .. } => {
            format!("({}).{field}", emit_expr_with_prefix(base, var_prefix))
        }
        PirExpr::Quantity { value, .. } => format!("{value:?}"),
        PirExpr::As { expr, .. } | PirExpr::CheckRange { expr, .. } => {
            emit_expr_with_prefix(expr, var_prefix)
        }
        PirExpr::Is { expr, .. } => format!("(({}) != 0)", emit_expr_with_prefix(expr, var_prefix)),
        PirExpr::MethodCall { method, args, .. } => emit_call_expr(method, args, var_prefix),
        PirExpr::Null
        | PirExpr::Format(_)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::Range { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Slice { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(_) => "INT64_C(0)".to_owned(),
    }
}

fn is_text_pir_expr(e: &PirExpr) -> bool {
    matches!(
        e,
        PirExpr::Text(_)
            | PirExpr::Var(_, Ty::Text)
            | PirExpr::Call {
                ret_ty: Ty::Text,
                ..
            }
            | PirExpr::Field { ty: Ty::Text, .. }
            | PirExpr::FieldExpr { ty: Ty::Text, .. }
    )
}

fn emit_binary_expr(
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    ty: &Ty,
    var_prefix: &str,
) -> String {
    let l = emit_expr_with_prefix(left, var_prefix);
    let r = emit_expr_with_prefix(right, var_prefix);
    if matches!(op, BinOp::Eq | BinOp::Ne) && (is_text_pir_expr(left) || is_text_pir_expr(right)) {
        let cmp = if op == BinOp::Eq { "==" } else { "!=" };
        return format!("(strcmp({l}, {r}) {cmp} 0)");
    }
    if *ty == Ty::Int {
        return match op {
            BinOp::Add => format!("prpl_add_i64({l}, {r}, 0)"),
            BinOp::Sub => format!("prpl_sub_i64({l}, {r}, 0)"),
            BinOp::Mul => format!("prpl_mul_i64({l}, {r}, 0)"),
            BinOp::Div => format!("prpl_div_i64({l}, {r}, 0)"),
            BinOp::Rem => format!("prpl_rem_i64({l}, {r}, 0)"),
            BinOp::Pow => format!("prpl_pow_i64({l}, {r}, 0)"),
            BinOp::Eq => format!("(({l}) == ({r}))"),
            BinOp::Ne => format!("(({l}) != ({r}))"),
            BinOp::Lt => format!("(({l}) < ({r}))"),
            BinOp::Le => format!("(({l}) <= ({r}))"),
            BinOp::Gt => format!("(({l}) > ({r}))"),
            BinOp::Ge => format!("(({l}) >= ({r}))"),
            BinOp::And => format!("(({l}) && ({r}))"),
            BinOp::Or => format!("(({l}) || ({r}))"),
        };
    }
    if op == BinOp::Pow {
        return format!("pow((double)({l}), (double)({r}))");
    }
    let sym = match op {
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Pow => unreachable!("handled above"),
    };
    format!("(({l}) {sym} ({r}))")
}

fn emit_call_expr(callee: &str, args: &[PirExpr], var_prefix: &str) -> String {
    if callee == "div" && args.len() == 2 {
        return format!(
            "prpl_div_i64({}, {}, 0)",
            emit_expr_with_prefix(&args[0], var_prefix),
            emit_expr_with_prefix(&args[1], var_prefix)
        );
    }
    if callee == "abs" && args.len() == 1 {
        return format!(
            "prpl_abs_i64({}, 0)",
            emit_expr_with_prefix(&args[0], var_prefix)
        );
    }
    if callee == "print"
        && let Some(PirExpr::Text(s)) = args.first()
    {
        return format!("puts(\"{}\")", escape_c_str(s));
    }
    let rendered = args
        .iter()
        .map(|a| emit_expr_with_prefix(a, var_prefix))
        .collect::<Vec<_>>()
        .join(", ");
    format!("prpl_fn_{callee}({rendered})")
}

pub(crate) fn escape_c_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}
