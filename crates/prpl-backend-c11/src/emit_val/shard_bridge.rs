//! Runtime symbol bridge and deterministic sharding helpers for parallel boxed-function units.

use std::collections::BTreeSet;
use std::fmt::Write as _;

/// A runtime helper bridged from `entry.c` into boxed-function shards via a thin trampoline.
pub(super) struct BridgeFn {
    pub(super) name: &'static str,
    pub(super) ret: &'static str,
    pub(super) params: &'static str,
    pub(super) args: &'static str,
}

macro_rules! bridge {
    ($name:literal, $ret:literal, $params:literal, $args:literal) => {
        BridgeFn {
            name: $name,
            ret: $ret,
            params: $params,
            args: $args,
        }
    };
}

/// Runtime functions exported on demand from `entry.c` when referenced by boxed-function shards.
pub(super) const SHARD_BRIDGE: &[BridgeFn] = &[
    bridge!(
        "prpl_arena_rewind",
        "void",
        "prpl_arena_mark_t mark",
        "mark"
    ),
    bridge!("prpl_arena_save", "prpl_arena_mark_t", "void", ""),
    bridge!(
        "prpl_enter_frame",
        "void",
        "prpl_unwind_frame_t *frame",
        "frame"
    ),
    bridge!(
        "prpl_limit_enter",
        "int64_t",
        "prpl_scope *scope, prpl_mem_budget_t *budget, prpl_val_t limit",
        "scope, budget, limit"
    ),
    bridge!(
        "prpl_limit_finish",
        "prpl_val_t",
        "prpl_scope *scope, prpl_mem_budget_t *budget, int64_t ceiling, prpl_val_t action",
        "scope, budget, ceiling, action"
    ),
    bridge!(
        "prpl_otel_span_enter",
        "prpl_otel_span_t",
        "const char *name",
        "name"
    ),
    bridge!("prpl_otel_span_exit", "void", "prpl_otel_span_t *sp", "sp"),
    bridge!("prpl_rethrow_fault", "void", "void", ""),
    bridge!("prpl_rt_alloc", "void *", "size_t n", "n"),
    bridge!("prpl_scope_begin", "void", "prpl_scope *scope", "scope"),
    bridge!(
        "prpl_scope_end",
        "prpl_val_t",
        "prpl_scope *scope, prpl_val_t result, bool commit",
        "scope, result, commit"
    ),
    bridge!(
        "prpl_usort_topk_i64",
        "prpl_uvec_i64_t",
        "prpl_uvec_i64_t xs, int64_t k, int line",
        "xs, k, line"
    ),
    bridge!(
        "prpl_utext_slice",
        "prpl_utext_t",
        "prpl_utext_t t, int64_t start, int64_t end",
        "t, start, end"
    ),
    bridge!(
        "prpl_uvec_i64_from_pv",
        "prpl_uvec_i64_t",
        "prpl_val_t v",
        "v"
    ),
    bridge!(
        "prpl_uvec_text_from_pv",
        "prpl_uvec_text_t",
        "prpl_val_t v",
        "v"
    ),
    bridge!(
        "pv_add",
        "prpl_val_t",
        "prpl_val_t a, prpl_val_t b, int line",
        "a, b, line"
    ),
    bridge!(
        "pv_as_cast",
        "prpl_val_t",
        "prpl_val_t v, const char *target",
        "v, target"
    ),
    bridge!(
        "pv_at",
        "prpl_val_t",
        "const prpl_vlist_t *list, int64_t i",
        "list, i"
    ),
    bridge!(
        "pv_attr",
        "prpl_val_t",
        "prpl_val_t v, const char *field",
        "v, field"
    ),
    bridge!(
        "pv_attr_at",
        "prpl_val_t",
        "prpl_val_t v, const char *field, int line",
        "v, field, line"
    ),
    bridge!("pv_bind", "prpl_val_t", "prpl_val_t v", "v"),
    bridge!(
        "pv_call_val",
        "prpl_val_t",
        "prpl_val_t fn, int argc, const prpl_val_t *argv",
        "fn, argc, argv"
    ),
    bridge!("pv_cmp_raw", "int", "prpl_val_t a, prpl_val_t b", "a, b"),
    bridge!(
        "pv_compare_length",
        "int",
        "prpl_val_t base, prpl_val_t rhs",
        "base, rhs"
    ),
    bridge!(
        "pv_concat_parts",
        "prpl_val_t",
        "int n, const prpl_val_t *parts",
        "n, parts"
    ),
    bridge!(
        "pv_div",
        "prpl_val_t",
        "prpl_val_t a, prpl_val_t b, int line",
        "a, b, line"
    ),
    bridge!(
        "pv_enum_new",
        "prpl_val_t",
        "const char *ename, const char *variant, int argc, const prpl_val_t *argv",
        "ename, variant, argc, argv"
    ),
    bridge!("pv_eq_raw", "bool", "prpl_val_t a, prpl_val_t b", "a, b"),
    bridge!(
        "pv_err",
        "prpl_val_t",
        "const char *kind, const char *msg",
        "kind, msg"
    ),
    bridge!(
        "pv_finish_comprehension",
        "void",
        "prpl_val_t result",
        "result"
    ),
    bridge!(
        "pv_finish_val",
        "prpl_val_t",
        "prpl_val_carry *slot",
        "slot"
    ),
    bridge!(
        "pv_fn",
        "prpl_val_t",
        "prpl_closure_fn_t fn, prpl_vrec_t *env",
        "fn, env"
    ),
    bridge!(
        "pv_free_text_carry",
        "void",
        "prpl_text_carry *slot",
        "slot"
    ),
    bridge!(
        "pv_index",
        "prpl_val_t",
        "prpl_val_t base, prpl_val_t idx, int line",
        "base, idx, line"
    ),
    bridge!(
        "pv_index_field",
        "prpl_val_t",
        "prpl_val_t base, prpl_val_t idx, const char *field, int idx_line, int field_line",
        "base, idx, field, idx_line, field_line"
    ),
    bridge!(
        "pv_indexed_get",
        "prpl_val_t",
        "prpl_val_t handle, prpl_val_t key",
        "handle, key"
    ),
    bridge!(
        "pv_invoke_abs",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_byte_len",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_div",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_env",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_float",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_int",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_len",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_max",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_min",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_read",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_sort",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_text",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!(
        "pv_invoke_write",
        "prpl_val_t",
        "const pv_builtin_args *call",
        "call"
    ),
    bridge!("pv_is_fail", "bool", "prpl_val_t v", "v"),
    bridge!(
        "pv_keep_text",
        "void",
        "prpl_text_carry *slot, prpl_val_t value, int line",
        "slot, value, line"
    ),
    bridge!(
        "pv_keep_val",
        "void",
        "prpl_val_carry *slot, prpl_val_t value",
        "slot, value"
    ),
    bridge!("pv_list_new", "prpl_val_t", "void", ""),
    bridge!(
        "pv_list_push_mut",
        "void",
        "prpl_vlist_t *l, prpl_val_t item",
        "l, item"
    ),
    bridge!(
        "pv_list_spread_mut",
        "void",
        "prpl_vlist_t *l, prpl_val_t src",
        "l, src"
    ),
    bridge!(
        "pv_member_list_push",
        "prpl_val_t",
        "const pv_method_args *call",
        "call"
    ),
    bridge!(
        "pv_method",
        "prpl_val_t",
        "const pv_method_args *call, const char *method, pv_member_fn list, pv_member_fn text",
        "call, method, list, text"
    ),
    bridge!(
        "pv_mul",
        "prpl_val_t",
        "prpl_val_t a, prpl_val_t b, int line",
        "a, b, line"
    ),
    bridge!("pv_neg", "prpl_val_t", "prpl_val_t a, int line", "a, line"),
    bridge!(
        "pv_pow",
        "prpl_val_t",
        "prpl_val_t a, prpl_val_t b, int line",
        "a, b, line"
    ),
    bridge!(
        "pv_print_parts",
        "void",
        "int n, const prpl_val_t *parts",
        "n, parts"
    ),
    bridge!("pv_rec_alloc", "prpl_vrec_t *", "int64_t cap", "cap"),
    bridge!(
        "pv_rec_get_field",
        "prpl_val_t",
        "prpl_val_t v, const char *key",
        "v, key"
    ),
    bridge!("pv_rec_new", "prpl_val_t", "void", ""),
    bridge!(
        "pv_rec_set_mut",
        "void",
        "prpl_vrec_t *r, const char *key, prpl_val_t val",
        "r, key, val"
    ),
    bridge!(
        "pv_rec_spread_mut",
        "void",
        "prpl_vrec_t *r, prpl_val_t src",
        "r, src"
    ),
    bridge!(
        "pv_rec_write",
        "void",
        "prpl_vrec_t *r, const char *key, prpl_val_t val, bool literal",
        "r, key, val, literal"
    ),
    bridge!(
        "pv_rem",
        "prpl_val_t",
        "prpl_val_t a, prpl_val_t b, int line",
        "a, b, line"
    ),
    bridge!(
        "pv_restore_text",
        "prpl_val_t",
        "const prpl_text_carry *slot",
        "slot"
    ),
    bridge!(
        "pv_self_push_in_parent",
        "void",
        "prpl_val_t *list, prpl_val_t item, int depth",
        "list, item, depth"
    ),
    bridge!(
        "pv_self_push_reclaim",
        "void",
        "prpl_val_t *list, prpl_val_t value, prpl_arena_mark_t mark",
        "list, value, mark"
    ),
    bridge!("pv_share", "prpl_val_t", "prpl_val_t v", "v"),
    bridge!(
        "pv_slice",
        "prpl_val_t",
        "prpl_val_t base, bool has_lo, prpl_val_t lo, bool has_hi, prpl_val_t hi",
        "base, has_lo, lo, has_hi, hi"
    ),
    bridge!(
        "pv_std_bits",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_board",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_crypto",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_data",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *args",
        "method, argc, args"
    ),
    bridge!(
        "pv_std_fs",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_json",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_map",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_meta",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_os",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_path",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_regex",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_sort",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *args, int line",
        "method, argc, args, line"
    ),
    bridge!(
        "pv_std_text",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_std_time",
        "prpl_val_t",
        "const char *method, int argc, const prpl_val_t *argv",
        "method, argc, argv"
    ),
    bridge!(
        "pv_stream_drain",
        "void",
        "prpl_val_t cursor, prpl_vlist_t *dst",
        "cursor, dst"
    ),
    bridge!("pv_stream_finish", "void", "prpl_val_t cursor", "cursor"),
    bridge!(
        "pv_stream_next",
        "bool",
        "prpl_vstream_t *st, prpl_val_t *out",
        "st, out"
    ),
    bridge!(
        "pv_stream_next_scoped",
        "bool",
        "prpl_vstream_t *st, prpl_val_t *item, prpl_arena_mark_t *mark",
        "st, item, mark"
    ),
    bridge!(
        "pv_stream_open",
        "prpl_val_t",
        "prpl_val_t source",
        "source"
    ),
    bridge!(
        "pv_sub",
        "prpl_val_t",
        "prpl_val_t a, prpl_val_t b, int line",
        "a, b, line"
    ),
    bridge!("pv_to_str", "const char *", "prpl_val_t v", "v"),
    bridge!("pv_truthy", "bool", "prpl_val_t v", "v"),
    bridge!("pv_unbox_bool", "bool", "prpl_val_t v", "v"),
    bridge!("pv_unbox_i64", "int64_t", "prpl_val_t v", "v"),
    bridge!("pv_unbox_text", "prpl_utext_t", "prpl_val_t v", "v"),
    bridge!("pv_validation_input", "prpl_val_t", "prpl_val_t v", "v"),
];

/// Symbols already defined inline or as types/globals in `preamble.c`, `unboxed_views.h`, or `shard_api.h`.
const SHARD_INLINE_SYMS: &[&str] = &[
    "g_prpl_allocation_line",
    "g_prpl_call_depth",
    "g_prpl_fault_hook",
    "g_prpl_in_fault",
    "g_prpl_unwind",
    "prpl_abs_i64",
    "prpl_add_i64",
    "prpl_allocation_site",
    "prpl_arena_mark_t",
    "prpl_bit_i64",
    "prpl_call_enter",
    "prpl_check_idx",
    "prpl_chomp",
    "prpl_div_i64",
    "prpl_fault",
    "prpl_mem_budget_t",
    "prpl_mul_i64",
    "prpl_neg_i64",
    "prpl_otel_span_t",
    "prpl_pow_i64",
    "prpl_rem_i64",
    "prpl_scope",
    "prpl_strdup",
    "prpl_sub_i64",
    "prpl_text_carry",
    "prpl_unwind_frame_t",
    "prpl_utext_byte_at",
    "prpl_utext_from_cstr",
    "prpl_utext_t",
    "prpl_utf8_len",
    "prpl_utf8_width",
    "prpl_uvec_bool_at",
    "prpl_uvec_bool_t",
    "prpl_uvec_f64_at",
    "prpl_uvec_f64_t",
    "prpl_uvec_i64_at",
    "prpl_uvec_i64_get",
    "prpl_uvec_i64_t",
    "prpl_uvec_text_at",
    "prpl_uvec_text_t",
    "prpl_val_carry",
    "prpl_val_t",
    "prpl_vlist_t",
    "prpl_vrec_t",
    "pv_bool",
    "pv_builtin_args",
    "pv_float",
    "pv_int",
    "pv_member_fn",
    "pv_method_args",
    "pv_null",
    "pv_resolve_idx",
    "pv_text",
    "pv_text_bytes",
    "pv_text_n",
];

/// Standard-library modules whose calls are specialized per literal method name when sharding.
const BRIDGED_STD_MODULES: &[&str] = &[
    "bits", "board", "crypto", "data", "fs", "json", "map", "meta", "os", "path", "regex", "sort",
    "text", "time",
];

pub(super) fn is_std_module_bridged(module: &str) -> bool {
    BRIDGED_STD_MODULES.contains(&module)
}

pub(super) fn std_method_bridge_name(module: &str, method: &str) -> String {
    format!("prpl_std_{module}__{method}")
}

/// Format a `std/*` module call, specializing literal methods when boxed sharding is enabled.
pub(super) fn format_std_call(
    sharded: bool,
    recorded: &mut BTreeSet<(String, String, bool)>,
    mname: &str,
    method: &str,
    an: &str,
    av: &str,
    line_arg: &str,
) -> String {
    if sharded && is_std_module_bridged(mname) {
        recorded.insert((mname.to_owned(), method.to_owned(), !line_arg.is_empty()));
        let sym = std_method_bridge_name(mname, method);
        return format!("{sym}({an}, {av}{line_arg})");
    }
    format!("pv_std_{mname}(\"{method}\", {an}, {av}{line_arg})")
}

/// Emit `extern` declarations for specialized `prpl_std_<mod>__<method>` helpers used in a shard.
pub(super) fn emit_shard_std_decls(
    out: &mut String,
    bodies: &[&str],
    all_calls: &BTreeSet<(String, String, bool)>,
) {
    let mut used = BTreeSet::new();
    for body in bodies {
        scan_c_idents(body, |ident| {
            if ident.starts_with("prpl_std_") {
                used.insert(ident.to_owned());
            }
            true
        });
    }
    for (module, method, has_line) in all_calls {
        let sym = std_method_bridge_name(module, method);
        if !used.contains(&sym) {
            continue;
        }
        let params = if *has_line {
            "int argc, const prpl_val_t *argv, int line"
        } else {
            "int argc, const prpl_val_t *argv"
        };
        let _ = writeln!(out, "extern prpl_val_t {sym}({params});");
    }
}

/// Emit literal-method `prpl_std_<mod>__<method>` trampolines in `entry.c` so Clang constant-folds
/// `strcmp(method, ...)` and dead-code-eliminates every unused stdlib method.
pub(super) fn emit_entry_std_bridges(
    out: &mut String,
    all_calls: &BTreeSet<(String, String, bool)>,
) {
    for (module, method, has_line) in all_calls {
        let sym = std_method_bridge_name(module, method);
        if *has_line {
            let _ = writeln!(
                out,
                "prpl_val_t {sym}(int argc, const prpl_val_t *argv, int line) {{ return pv_std_{module}(\"{method}\", argc, argv, line); }}"
            );
        } else {
            let _ = writeln!(
                out,
                "prpl_val_t {sym}(int argc, const prpl_val_t *argv) {{ return pv_std_{module}(\"{method}\", argc, argv); }}"
            );
        }
    }
}

fn find_bridge(ident: &str) -> Option<&'static BridgeFn> {
    SHARD_BRIDGE.iter().find(|entry| entry.name == ident)
}

fn is_user_generated_ident(ident: &str) -> bool {
    ident.starts_with("prpl_v_")
        || ident.starts_with("prpl_p_")
        || ident.starts_with("prpl_fn_")
        || ident.starts_with("prpl_ufn_")
        || ident.starts_with("prpl_uv_")
        || ident.starts_with("prpl_lam_")
        || ident.starts_with("prpl_rec_")
        || ident.starts_with("prpl_first_")
        || ident.starts_with("prpl_last_")
        || ident.starts_with("prpl_member_")
        || ident.starts_with("prpl_std_")
}

/// Scan a C source snippet, invoking `visit` on every C identifier outside string/char literals.
fn scan_c_idents(source: &str, mut visit: impl FnMut(&str) -> bool) -> bool {
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || b == b'\'' {
            let quote = b;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if !visit(&source[start..i]) {
                return false;
            }
            continue;
        }
        i += 1;
    }
    true
}

/// Return `true` if every runtime symbol referenced by `source` is available to a boxed shard.
pub(super) fn is_shard_eligible(source: &str) -> bool {
    scan_c_idents(source, |ident| {
        if !(ident.starts_with("pv_") || ident.starts_with("prpl_") || ident.starts_with("g_prpl_"))
        {
            return true;
        }
        is_user_generated_ident(ident)
            || SHARD_INLINE_SYMS.contains(&ident)
            || find_bridge(ident).is_some()
    })
}

/// Collect all bridged runtime symbols referenced by `source`.
pub(super) fn referenced_bridge_syms(source: &str, out: &mut BTreeSet<&'static str>) {
    scan_c_idents(source, |ident| {
        if let Some(entry) = find_bridge(ident) {
            out.insert(entry.name);
        }
        true
    });
}

/// Emit `extern` declarations and `#define` redirects in a shard for its referenced runtime calls.
pub(super) fn emit_shard_bridge_decls(out: &mut String, used: &BTreeSet<&'static str>) {
    for entry in SHARD_BRIDGE {
        if !used.contains(entry.name) {
            continue;
        }
        let _ = writeln!(
            out,
            "extern {} prpl_rt_{}({});",
            entry.ret, entry.name, entry.params
        );
        let _ = writeln!(out, "#define {} prpl_rt_{}", entry.name, entry.name);
    }
}

/// Emit external trampoline definitions in `entry.c` for runtime symbols used by shards.
pub(super) fn emit_entry_bridges(out: &mut String, used: &BTreeSet<&'static str>) {
    for entry in SHARD_BRIDGE {
        if !used.contains(entry.name) {
            continue;
        }
        if entry.ret == "void" {
            let _ = writeln!(
                out,
                "void prpl_rt_{}({}) {{ {}({}); }}",
                entry.name, entry.params, entry.name, entry.args
            );
        } else {
            let _ = writeln!(
                out,
                "{} prpl_rt_{}({}) {{ return {}({}); }}",
                entry.ret, entry.name, entry.params, entry.name, entry.args
            );
        }
    }
}

/// Deterministic FNV-1a 64-bit shard assignment so edits to one function never reshuffle others.
pub(super) fn shard_index(name: &str, shard_count: usize) -> usize {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    usize::try_from(hash % u64::try_from(shard_count).unwrap_or(1)).unwrap_or(0)
}

#[cfg(test)]
#[path = "shard_bridge_tests.rs"]
mod tests;
