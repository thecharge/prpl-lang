//! In-process Cranelift direct native `.o` compilation pipeline (`Target 1, Path B`).
//!
//! Lowers verified PIR modules (integers, floats, booleans, text, lists, records,
//! branches, loops, calls, `print`, and C `main(argc, argv)` entry shim) directly into
//! verified Cranelift CLIF SSA and emits a relocatable ELF/Mach-O/COFF `.o` in-process
//! via `cranelift-object` under `#![forbid(unsafe_code)]`.

use crate::native_abi::{RuntimeFuncs, StringPool, clif_type};
use crate::native_consts::collect_native_consts;
use crate::native_eligible::check_native_eligibility;
use crate::native_lower::{LowerEnv, lower_c_main, lower_user_fn};
use cranelift_codegen::ir::{AbiParam, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::verify_function;
use cranelift_frontend::FunctionBuilderContext;
use cranelift_module::{FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use prpl_check::Ty;
use prpl_pir::{PirModule, pir_verify};
use std::collections::BTreeMap;
use std::time::Instant;

/// Native relocatable object artifact emitted in-process by Cranelift.
#[derive(Debug, Clone)]
pub struct NativeObjectArtifact {
    /// Verified Cranelift CLIF IR text for all lowered functions including `main`.
    pub clif_ir: String,
    /// Names of PRPL functions lowered into the object file.
    pub compiled_functions: Vec<String>,
    /// Native ELF/Mach-O/COFF `.o` bytes ready to link with `libprpl_rt.a`.
    pub object_bytes: Vec<u8>,
    /// In-process Cranelift lowering + codegen duration in microseconds.
    pub compile_us: u64,
}

/// Compile a verified [`PirModule`] directly into a native relocatable `.o` in-process
/// via Cranelift (`cranelift-object`), with zero C compiler subprocess on user code.
pub fn compile_native_object(module: &PirModule) -> Result<NativeObjectArtifact, String> {
    let start = Instant::now();
    pir_verify(module)?;
    check_native_eligibility(module)?;

    let (mut obj_mod, ptr_ty) = create_host_object_module()?;

    let rt = RuntimeFuncs::declare(&mut obj_mod, ptr_ty)?;
    let (func_ids, func_sigs) = declare_user_functions(&mut obj_mod, module, ptr_ty)?;
    let (record_slots, record_counts) = build_record_layouts(module);
    let module_consts = collect_native_consts(module);
    let main_id = declare_c_main(&mut obj_mod, ptr_ty)?;

    let env = LowerEnv {
        func_ids: &func_ids,
        func_sigs: &func_sigs,
        record_slots: &record_slots,
        record_counts: &record_counts,
        module_consts: &module_consts,
        rt,
        ptr_ty,
    };

    let mut strings = StringPool::default();
    let mut clif_ir = String::new();
    let mut compiled_functions = Vec::with_capacity(module.functions.len());
    let mut fb_ctx = FunctionBuilderContext::new();
    let mut ctx = obj_mod.make_context();

    let mut ordered_fns: Vec<&prpl_pir::PirFn> = module.functions.iter().collect();
    ordered_fns.sort_by_key(|f| crate::clif_compiler::cluster_layout_key(f));

    for func in ordered_fns {
        let fid = func_ids[&func.name];
        ctx.func.signature = obj_mod
            .declarations()
            .get_function_decl(fid)
            .signature
            .clone();
        lower_user_fn(
            &mut obj_mod,
            &mut strings,
            &env,
            &mut ctx,
            &mut fb_ctx,
            func,
        )?;
        verify_and_define(&mut obj_mod, fid, &func.name, &mut ctx, &mut clif_ir)?;
        compiled_functions.push(func.name.clone());
    }

    ctx.func.signature = obj_mod
        .declarations()
        .get_function_decl(main_id)
        .signature
        .clone();
    lower_c_main(
        &mut obj_mod,
        &mut strings,
        &env,
        &mut ctx,
        &mut fb_ctx,
        module,
    )?;
    verify_and_define(&mut obj_mod, main_id, "main", &mut ctx, &mut clif_ir)?;

    let product = obj_mod.finish();
    let object_bytes = product
        .emit()
        .map_err(|e| format!(prpl_diag::error_text!(emit_cranelift_object), e))?;
    let compile_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
    Ok(NativeObjectArtifact {
        clif_ir,
        compiled_functions,
        object_bytes,
        compile_us,
    })
}

type FnSigMap = BTreeMap<String, (Vec<Ty>, Ty)>;
type RecordSlotMap = BTreeMap<(String, String), (i64, Ty)>;

fn create_host_object_module() -> Result<(ObjectModule, cranelift_codegen::ir::Type), String> {
    let mut flag_builder = settings::builder();
    flag_builder
        .set("opt_level", "speed")
        .map_err(|e| format!(prpl_diag::error_text!(cranelift_flags), e))?;
    flag_builder
        .set("is_pic", "true")
        .map_err(|e| format!(prpl_diag::error_text!(cranelift_flags), e))?;
    let isa_builder =
        cranelift_native::builder().map_err(|e| format!(prpl_diag::error_text!(host_isa), e))?;
    let isa = isa_builder
        .finish(settings::Flags::new(flag_builder))
        .map_err(|e| format!(prpl_diag::error_text!(finish_isa), e))?;
    let ptr_ty = isa.pointer_type();
    let obj_builder = ObjectBuilder::new(
        isa,
        "prpl_cranelift_native",
        cranelift_module::default_libcall_names(),
    )
    .map_err(|e| format!(prpl_diag::error_text!(object_builder), e))?;
    Ok((ObjectModule::new(obj_builder), ptr_ty))
}

fn declare_user_functions(
    obj_mod: &mut ObjectModule,
    module: &PirModule,
    ptr_ty: cranelift_codegen::ir::Type,
) -> Result<(BTreeMap<String, FuncId>, FnSigMap), String> {
    let mut func_ids = BTreeMap::new();
    let mut func_sigs = BTreeMap::new();
    let mut ordered_fns: Vec<&prpl_pir::PirFn> = module.functions.iter().collect();
    ordered_fns.sort_by_key(|f| crate::clif_compiler::cluster_layout_key(f));

    for func in ordered_fns {
        let mut sig = obj_mod.make_signature();
        let mut param_tys = Vec::with_capacity(func.params.len());
        for (_, pty) in &func.params {
            sig.params.push(AbiParam::new(clif_type(pty, ptr_ty)));
            param_tys.push(pty.clone());
        }
        sig.returns
            .push(AbiParam::new(clif_type(&func.ret, ptr_ty)));
        let sym = format!("prpl_fn_{}", func.name);
        let id = obj_mod
            .declare_function(&sym, Linkage::Local, &sig)
            .map_err(|e| format!(prpl_diag::error_text!(declare_function), func.name, e))?;
        func_ids.insert(func.name.clone(), id);
        func_sigs.insert(func.name.clone(), (param_tys, func.ret.clone()));
    }
    Ok((func_ids, func_sigs))
}

fn declare_c_main(
    obj_mod: &mut ObjectModule,
    ptr_ty: cranelift_codegen::ir::Type,
) -> Result<FuncId, String> {
    let mut sig = obj_mod.make_signature();
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(ptr_ty));
    sig.returns.push(AbiParam::new(types::I32));
    obj_mod
        .declare_function("main", Linkage::Export, &sig)
        .map_err(|e| format!(prpl_diag::error_text!(declare_function), "main", e))
}

fn build_record_layouts(module: &PirModule) -> (RecordSlotMap, BTreeMap<String, i64>) {
    let mut slots = BTreeMap::new();
    let mut counts = BTreeMap::new();
    for (rec_name, schema) in &module.records {
        for (idx, field) in schema.fields.iter().enumerate() {
            let slot = i64::try_from(idx).unwrap_or(0);
            slots.insert(
                (rec_name.clone(), field.name.clone()),
                (slot, field.ty.clone()),
            );
        }
        counts.insert(
            rec_name.clone(),
            i64::try_from(schema.fields.len()).unwrap_or(0),
        );
    }
    (slots, counts)
}

fn verify_and_define(
    obj_mod: &mut ObjectModule,
    fid: FuncId,
    name: &str,
    ctx: &mut cranelift_codegen::Context,
    clif_ir: &mut String,
) -> Result<(), String> {
    verify_function(&ctx.func, obj_mod.isa())
        .map_err(|e| format!(prpl_diag::error_text!(verify_cranelift_function), name, e))?;
    clif_ir.push_str(&ctx.func.display().to_string());
    clif_ir.push('\n');
    obj_mod
        .define_function(fid, ctx)
        .map_err(|e| format!(prpl_diag::error_text!(define_function), name, e))?;
    obj_mod.clear_context(ctx);
    Ok(())
}
