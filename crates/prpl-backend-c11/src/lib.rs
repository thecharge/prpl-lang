//! Portable strict ISO C11 backend adapter, stackless state-machine emitter,
//! and MIT `zig cc` cross-compilation driver (`Tasks 6.6–6.8`).

pub mod c_runtime;
pub mod c_runtime_std;
pub mod cas_cache;
pub mod container;
pub mod cross;
pub mod embedded;
pub mod emit_coro;
mod emit_sync;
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

pub(crate) use emit_sync::emit_expr_with_prefix;
use emit_sync::{
    emit_block_with_defers, emit_csv_loader, emit_fn_decl, emit_fn_decl_schemata,
    emit_record_struct,
};
use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_check::{Ty, WaitKind};
use prpl_pir::{PirBuildMeta, PirExternFn, PirModule, PirTest, pir_verify};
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
        if module
            .functions
            .iter()
            .any(|f| f.name == "main" && f.params.is_empty())
        {
            out.push_str("    (void)prpl_fn_main();\n");
        }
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
        "const char *const PRPL_META_AUTHOR = \"Radoslav Sandov\";"
    );
    let _ = writeln!(
        out,
        "const char *const PRPL_META_ABOUT = \"PRPL by Radoslav Sandov (https://sndv.xyz) — compiled zero-GC systems language\";"
    );
    let _ = writeln!(out, "const char *const PRPL_META_LICENSE = \"MIT\";");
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
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__)
#include <errno.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdatomic.h>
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
