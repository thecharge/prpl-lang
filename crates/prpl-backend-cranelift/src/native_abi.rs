//! C ABI runtime function imports and read-only string literal pool for
//! the in-process Cranelift direct-`.o` native backend.

use cranelift_codegen::ir::{AbiParam, InstBuilder, Type, Value, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use cranelift_object::ObjectModule;
use prpl_check::Ty;
use std::collections::BTreeMap;

/// Map a PRPL static type to its Cranelift ABI value type.
pub(crate) fn clif_type(ty: &Ty, ptr_ty: Type) -> Type {
    match ty {
        Ty::Float => types::F64,
        Ty::Text | Ty::List(_) | Ty::Record(_) => ptr_ty,
        Ty::Int | Ty::Bool | Ty::Void | Ty::Decimal | Ty::Data | Ty::Unknown => types::I64,
        Ty::Result(ok) => clif_type(ok, ptr_ty),
    }
}

/// Imported C ABI runtime helper functions provided by `libprpl_rt.a`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RuntimeFuncs {
    pub print_i64: FuncId,
    pub print_f64: FuncId,
    pub print_bool: FuncId,
    pub print_str: FuncId,
    pub print_text: FuncId,
    pub print_newline: FuncId,
    pub text_new: FuncId,
    pub text_concat: FuncId,
    pub text_from_i64: FuncId,
    pub text_from_f64: FuncId,
    pub text_from_bool: FuncId,
    pub text_byte_len: FuncId,
    pub text_byte_at: FuncId,
    pub text_slice: FuncId,
    pub text_eq: FuncId,
    pub text_len: FuncId,
    pub list_new: FuncId,
    pub list_push: FuncId,
    pub list_len: FuncId,
    pub list_get: FuncId,
    pub list_set: FuncId,
    pub args_init: FuncId,
    pub rec_new: FuncId,
    pub rec_get: FuncId,
    pub rec_set: FuncId,
    pub rt_assert: FuncId,
    pub rt_exit: FuncId,
    pub pow_i64: FuncId,
    pub pow_f64: FuncId,
    pub fmod_f64: FuncId,
    pub math_sqrt: FuncId,
    pub math_abs_f64: FuncId,
    pub math_floor: FuncId,
    pub math_ceil: FuncId,
    pub math_sin: FuncId,
    pub math_cos: FuncId,
}

impl RuntimeFuncs {
    /// Declare all `libprpl_rt.a` C ABI symbols as `Linkage::Import` in `obj_mod`.
    pub(crate) fn declare(obj_mod: &mut ObjectModule, ptr_ty: Type) -> Result<Self, String> {
        let p = declare_print_text(obj_mod, ptr_ty)?;
        let c = declare_collections(obj_mod, ptr_ty)?;
        let m = declare_math_faults(obj_mod, ptr_ty)?;
        Ok(Self {
            print_i64: p[0],
            print_f64: p[1],
            print_bool: p[2],
            print_str: p[3],
            print_text: p[4],
            print_newline: p[5],
            text_new: p[6],
            text_concat: p[7],
            text_from_i64: p[8],
            text_from_f64: p[9],
            text_from_bool: p[10],
            text_byte_len: p[11],
            text_byte_at: p[12],
            text_slice: p[13],
            text_eq: p[14],
            text_len: p[15],
            list_new: c[0],
            list_push: c[1],
            list_len: c[2],
            list_get: c[3],
            list_set: c[4],
            args_init: c[5],
            rec_new: c[6],
            rec_get: c[7],
            rec_set: c[8],
            rt_assert: m[0],
            rt_exit: m[1],
            pow_i64: m[2],
            pow_f64: m[3],
            fmod_f64: m[4],
            math_sqrt: m[5],
            math_abs_f64: m[6],
            math_floor: m[7],
            math_ceil: m[8],
            math_sin: m[9],
            math_cos: m[10],
        })
    }
}

fn declare_batch<const N: usize>(
    obj_mod: &mut ObjectModule,
    specs: [(&str, &[Type], &[Type]); N],
) -> Result<[FuncId; N], String> {
    let mut out = [FuncId::from_u32(0); N];
    for (slot, (name, params, returns)) in out.iter_mut().zip(specs) {
        *slot = decl(obj_mod, name, params, returns)?;
    }
    Ok(out)
}

fn declare_print_text(obj_mod: &mut ObjectModule, ptr_ty: Type) -> Result<[FuncId; 16], String> {
    let (i64_t, f64_t) = (types::I64, types::F64);
    declare_batch(
        obj_mod,
        [
            ("prpl_rt_print_i64", &[i64_t], &[]),
            ("prpl_rt_print_f64", &[f64_t], &[]),
            ("prpl_rt_print_bool", &[i64_t], &[]),
            ("prpl_rt_print_str", &[ptr_ty, i64_t], &[]),
            ("prpl_rt_print_text", &[ptr_ty], &[]),
            ("prpl_rt_print_newline", &[], &[]),
            ("prpl_rt_text_new", &[ptr_ty, i64_t], &[ptr_ty]),
            ("prpl_rt_text_concat", &[ptr_ty, ptr_ty], &[ptr_ty]),
            ("prpl_rt_text_from_i64", &[i64_t], &[ptr_ty]),
            ("prpl_rt_text_from_f64", &[f64_t], &[ptr_ty]),
            ("prpl_rt_text_from_bool", &[i64_t], &[ptr_ty]),
            ("prpl_rt_text_byte_len", &[ptr_ty], &[i64_t]),
            ("prpl_rt_text_byte_at", &[ptr_ty, i64_t], &[i64_t]),
            ("prpl_rt_text_slice", &[ptr_ty, i64_t, i64_t], &[ptr_ty]),
            ("prpl_rt_text_eq", &[ptr_ty, ptr_ty], &[i64_t]),
            ("prpl_rt_text_len", &[ptr_ty], &[i64_t]),
        ],
    )
}

fn declare_collections(obj_mod: &mut ObjectModule, ptr_ty: Type) -> Result<[FuncId; 9], String> {
    let (i64_t, i32_t) = (types::I64, types::I32);
    declare_batch(
        obj_mod,
        [
            ("prpl_rt_list_new", &[i64_t], &[ptr_ty]),
            ("prpl_rt_list_push", &[ptr_ty, i64_t], &[]),
            ("prpl_rt_list_len", &[ptr_ty], &[i64_t]),
            ("prpl_rt_list_get", &[ptr_ty, i64_t], &[i64_t]),
            ("prpl_rt_list_set", &[ptr_ty, i64_t, i64_t], &[]),
            ("prpl_rt_args_init", &[i32_t, ptr_ty], &[ptr_ty]),
            ("prpl_rt_rec_new", &[i64_t], &[ptr_ty]),
            ("prpl_rt_rec_get", &[ptr_ty, i64_t], &[i64_t]),
            ("prpl_rt_rec_set", &[ptr_ty, i64_t, i64_t], &[]),
        ],
    )
}

fn declare_math_faults(obj_mod: &mut ObjectModule, ptr_ty: Type) -> Result<[FuncId; 11], String> {
    let (i64_t, f64_t) = (types::I64, types::F64);
    declare_batch(
        obj_mod,
        [
            ("prpl_rt_assert", &[i64_t, ptr_ty, i64_t], &[]),
            ("prpl_rt_exit", &[i64_t, ptr_ty], &[]),
            ("prpl_rt_pow_i64", &[i64_t, i64_t], &[i64_t]),
            ("prpl_rt_pow_f64", &[f64_t, f64_t], &[f64_t]),
            ("fmod", &[f64_t, f64_t], &[f64_t]),
            ("prpl_rt_math_sqrt", &[f64_t], &[f64_t]),
            ("prpl_rt_math_abs_f64", &[f64_t], &[f64_t]),
            ("prpl_rt_math_floor", &[f64_t], &[f64_t]),
            ("prpl_rt_math_ceil", &[f64_t], &[f64_t]),
            ("prpl_rt_math_sin", &[f64_t], &[f64_t]),
            ("prpl_rt_math_cos", &[f64_t], &[f64_t]),
        ],
    )
}

fn decl(
    obj_mod: &mut ObjectModule,
    name: &str,
    params: &[Type],
    returns: &[Type],
) -> Result<FuncId, String> {
    let mut sig = obj_mod.make_signature();
    for &ty in params {
        sig.params.push(AbiParam::new(ty));
    }
    for &ty in returns {
        sig.returns.push(AbiParam::new(ty));
    }
    obj_mod
        .declare_function(name, Linkage::Import, &sig)
        .map_err(|e| format!(prpl_diag::error_text!(clif_declare_runtime_symbol), name, e))
}

/// Deduplicated pool of read-only string literals emitted into `.rodata`.
#[derive(Default)]
pub(crate) struct StringPool {
    entries: BTreeMap<String, DataId>,
    next_id: usize,
}

impl StringPool {
    /// Intern `text` in `.rodata` and emit `(ptr, byte_len)` constants in `builder`.
    pub(crate) fn emit_slice(
        &mut self,
        obj_mod: &mut ObjectModule,
        builder: &mut FunctionBuilder<'_>,
        ptr_ty: Type,
        text: &str,
    ) -> Result<(Value, Value), String> {
        let data_id = self.intern(obj_mod, text)?;
        let gv = obj_mod.declare_data_in_func(data_id, builder.func);
        let ptr = builder.ins().symbol_value(ptr_ty, gv);
        let len = i64::try_from(text.len())
            .map_err(|_| prpl_diag::error_text!(clif_string_too_long).to_owned())?;
        let len_val = builder.ins().iconst(types::I64, len);
        Ok((ptr, len_val))
    }

    fn intern(&mut self, obj_mod: &mut ObjectModule, text: &str) -> Result<DataId, String> {
        if let Some(&id) = self.entries.get(text) {
            return Ok(id);
        }
        let sym = format!(".Lprpl_str_{}", self.next_id);
        self.next_id += 1;
        let data_id = obj_mod
            .declare_data(&sym, Linkage::Local, false, false)
            .map_err(|e| format!(prpl_diag::error_text!(clif_declare_string_data), sym, e))?;
        let mut desc = DataDescription::new();
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(0);
        desc.define(bytes.into_boxed_slice());
        obj_mod
            .define_data(data_id, &desc)
            .map_err(|e| format!(prpl_diag::error_text!(clif_define_string_data), sym, e))?;
        self.entries.insert(text.to_owned(), data_id);
        Ok(data_id)
    }
}
