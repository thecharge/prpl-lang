//! Portable strict ISO C11 backend adapter, stackless state-machine emitter,
//! and MIT `zig cc` cross-compilation driver (`Tasks 6.6–6.8`).

pub mod c_runtime;
pub mod c_runtime_std;
pub mod cas_cache;
pub mod container;
pub mod cross;
mod units;
pub use units::{NativeUnits, compile_units, emit_native_units};
pub mod embedded;
pub mod embedded_stack;
pub mod emit_coro;
mod emit_sync;
pub mod emit_val;
pub mod emit_val_ext;
mod range;
pub mod rt_archive;
pub mod rt_precompile;
pub mod shared_abi;
pub mod statemachine;
pub mod test_bundle;
pub mod tls_target;

pub use container::{
    ContainerBundleReport, build_rootless_container_bundle,
    build_rootless_container_bundle_with_caps, linux_sandbox_constructor_c,
};
pub use cross::{BuildOptions, CrossTarget, build_compiler_args, compile_c11_with_options};
pub use embedded::{
    EMBEDDED_C_HEADER, EmbeddedArch, EmbeddedBuildReport, check_embedded_subset,
    compile_embedded_object, emit_embedded_c11, emit_embedded_for_arch,
};
pub use emit_val::module_uses_tls;
pub use statemachine::{STATE_MACHINE_RUNTIME, emit_may_wait_fn};
pub use tls_target::{
    TargetCapabilitiesReceipt, TlsProvider, TlsTargetError, build_capabilities_receipt,
    capabilities_receipt_path, validate_tls_target, write_capabilities_receipt,
};

pub(crate) use emit_sync::emit_expr_with_prefix;
use emit_sync::{
    emit_block_with_defers, emit_csv_loader, emit_fn_decl, emit_fn_decl_schemata,
    emit_record_struct,
};
use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_pir::{PirBuildMeta, PirExternFn, PirModule, PirTest, pir_verify};
use prpl_types::{Ty, WaitKind};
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
    emit_c11_internal(module, test_index, false, HOSTED_HEADERS)
}

/// Emit strict ISO C11 with single-compile `PRPL_MUTANT_ID` schemata switches (`Task 6.4`).
pub fn emit_c11_with_schemata(
    module: &PirModule,
    test_index: Option<usize>,
) -> Result<String, String> {
    emit_c11_internal(module, test_index, true, HOSTED_HEADERS)
}

fn emit_c11_internal(
    module: &PirModule,
    test_index: Option<usize>,
    enable_schemata: bool,
    headers: &str,
) -> Result<String, String> {
    pir_verify(module)?;
    let needs_val = emit_val::needs_value_emitter(module, test_index);
    if needs_val {
        return if enable_schemata {
            Err(prpl_diag::error_text!(scalar_schema_backend).into())
        } else {
            emit_val::emit_with_headers(module, test_index, headers)
        };
    }
    let mut out = String::with_capacity(4096);
    push_preamble(&mut out, headers);
    emit_build_meta(&mut out, &module.build_meta);
    if enable_schemata {
        out.push_str(SCHEMATA_RUNTIME);
    }
    let reachable_fns = test_index.map(|i| emit_val::reachable_fn_indices(module, i));
    emit_scalar_functions(&mut out, module, reachable_fns.as_ref(), enable_schemata);

    emit_scalar_main(&mut out, module, test_index)?;
    Ok(out)
}

fn emit_scalar_functions(
    out: &mut String,
    module: &PirModule,
    reachable_fns: Option<&std::collections::BTreeSet<usize>>,
    enable_schemata: bool,
) {
    let is_reachable = |idx: usize| reachable_fns.is_none_or(|set| set.contains(&idx));
    if module
        .functions
        .iter()
        .enumerate()
        .any(|(idx, f)| is_reachable(idx) && f.wait_kind == WaitKind::MayWait)
    {
        out.push_str(STATE_MACHINE_RUNTIME);
    }

    for ex in &module.externs {
        emit_extern_proto(out, ex);
    }

    for schema in module.records.values() {
        let packed = module.packed_records.contains(&schema.name);
        let align = module.record_aligns.get(&schema.name).copied();
        emit_record_struct(out, schema, packed, align);
        emit_csv_loader(out, schema);
    }

    // Calls may point forward or form recursive groups, including under schemata.
    for (idx, func) in module.functions.iter().enumerate() {
        if is_reachable(idx) {
            let _ = writeln!(out, "{};", emit_sync::fn_signature(func));
        }
    }

    let mut mutant_id = 1u32;
    for (idx, func) in module.functions.iter().enumerate() {
        if !is_reachable(idx) {
            continue;
        }
        if func.wait_kind == WaitKind::MayWait {
            emit_may_wait_fn(out, func);
        } else if enable_schemata {
            emit_fn_decl_schemata(out, func, &mut mutant_id);
        } else {
            emit_fn_decl(out, func);
        }
    }
}

const TEST_ENTRY: &str = include_str!("../c_src/test_entry.c");

fn emit_scalar_main(
    out: &mut String,
    module: &PirModule,
    test_index: Option<usize>,
) -> Result<(), String> {
    out.push_str("int main(void) {\n");
    if let Some(idx) = test_index {
        let t: &PirTest = module
            .tests
            .get(idx)
            .ok_or_else(|| format!(prpl_diag::error_text!(test_index), idx))?;
        out.push_str(TEST_ENTRY);
        emit_block_with_defers(out, &t.body, 1, &Ty::Int);
    } else {
        emit_block_with_defers(out, &module.main_stmts, 1, &Ty::Int);
        if module
            .functions
            .iter()
            .any(|f| f.name == "main" && f.params.is_empty())
        {
            out.push_str("    (void)prpl_fn_main();\n");
        }
    }
    out.push_str("    return 0;\n}\n");
    Ok(())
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

const SCHEMATA_RUNTIME: &str = include_str!("../c_src/schemata.c");

const HOSTED_HEADERS: &str = include_str!("../c_src/hosted_headers.h");

/// Bind hosted C entry parameters to the freestanding ABI during preprocessing.
/// The preprocessor leaves comments and user string literals intact.
pub fn push_freestanding_program(out: &mut String, program: &str) {
    out.push_str(include_str!("../c_src/freestanding_entry.h"));
    out.push_str(program);
    out.push_str("\n#undef main\n#undef _c_argc\n#undef _c_argv\n");
}

pub(crate) fn push_preamble(out: &mut String, headers: &str) {
    out.push_str(headers);
    let _ = writeln!(
        out,
        "#define PRPL_ATOMIC_WRITE {:?}",
        prpl_constants::ATOMIC_WRITE
    );
    let _ = writeln!(
        out,
        "#define PRPL_REMOVE_WRITE {:?}",
        prpl_constants::REMOVE_WRITE
    );
    let _ = writeln!(
        out,
        "#define PRPL_ATOMIC_LINES {:?}",
        prpl_constants::ATOMIC_LINES
    );
    let keys = prpl_constants::SECRET_REDACT_KEYS
        .iter()
        .map(|key| format!("{key:?}"))
        .collect::<Vec<_>>()
        .join(",");
    let _ = writeln!(out, "#define PRPL_SECRET_LOG_KEYS {keys}");
    let _ = writeln!(
        out,
        "#define PRPL_REDACTED_LOG_VALUE {:?}",
        prpl_constants::REDACTED_LOG_VALUE
    );
    out.push_str(prpl_constants::env::C_HEADER);
    out.push_str(prpl_constants::memory::C_HEADER);
    out.push_str(prpl_constants::memory::STORAGE_HEADER);
    out.push_str(&prpl_constants::http::c_header());
    out.push_str(&prpl_constants::regex_limits());
    let _ = writeln!(
        out,
        "#define PRPL_FRAME_GROUP_LANES {}u",
        prpl_constants::FRAME_GROUP_LANES
    );
    out.push_str(prpl_diag::code::C_HEADER);
    out.push_str(prpl_diag::native::C_HEADER);
    let _ = writeln!(
        out,
        "#define PRPL_MSG_PROTO_INVALID_HEX \"{}\"",
        prpl_diag::stdlib::PROTO_INVALID_HEX
    );
    out.push_str(include_str!("../c_src/preamble.c"));
}

pub(crate) fn c_type(ty: &Ty) -> String {
    match ty {
        Ty::Int => "int64_t".into(),
        Ty::Float => "double".into(),
        Ty::Decimal | Ty::Text => "const char *".into(),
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
            '\0' => out.push_str("\\000"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod native_launch;
