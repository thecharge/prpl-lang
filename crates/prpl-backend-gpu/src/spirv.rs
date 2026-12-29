//! Binary SPIR-V 1.3 compute shader codegen & structural validator (`Task 15.8`, `S-L3-5`).

use crate::spirv_reduce::{emit_reduce_sum_f32_spirv, emit_warp_reduce_sum_f32_spirv};
use crate::{GpuBinOp, GpuKernelKind, GpuKernelSpec, SPIRV_MAGIC};
use rspirv::binary::Assemble;
use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{
    AddressingModel, BuiltIn, Capability, Decoration, ExecutionMode, ExecutionModel,
    FunctionControl, MemoryModel, SelectionControl, StorageClass,
};

pub(crate) struct CommonIds {
    pub(crate) void: u32,
    pub(crate) fn_ty: u32,
    pub(crate) bool_ty: u32,
    pub(crate) u32_ty: u32,
    pub(crate) f32_ty: u32,
    pub(crate) ptr_in_u32: u32,
    pub(crate) ptr_pc_count: u32,
    pub(crate) ptr_pc_scalar: u32,
    pub(crate) gid_var: u32,
    pub(crate) pc_var: u32,
}

fn declare_common(b: &mut Builder) -> CommonIds {
    let void = b.type_void();
    let fn_ty = b.type_function(void, vec![]);
    let bool_ty = b.type_bool();
    let u32_ty = b.type_int(32, 0);
    let f32_ty = b.type_float(32);
    let v3u32_ty = b.type_vector(u32_ty, 3);
    let ptr_in_v3u32 = b.type_pointer(None, StorageClass::Input, v3u32_ty);
    let ptr_in_u32 = b.type_pointer(None, StorageClass::Input, u32_ty);

    let gid_var = b.variable(ptr_in_v3u32, None, StorageClass::Input, None);
    b.decorate(
        gid_var,
        Decoration::BuiltIn,
        [Operand::BuiltIn(BuiltIn::GlobalInvocationId)],
    );

    // PushConstant { n: u32 (offset 0), a: f32 (offset 4) }
    let pc_struct = b.type_struct(vec![u32_ty, f32_ty]);
    b.decorate(pc_struct, Decoration::Block, []);
    b.member_decorate(pc_struct, 0, Decoration::Offset, [Operand::LiteralBit32(0)]);
    b.member_decorate(pc_struct, 1, Decoration::Offset, [Operand::LiteralBit32(4)]);
    let ptr_pc_struct = b.type_pointer(None, StorageClass::PushConstant, pc_struct);
    let ptr_pc_count = b.type_pointer(None, StorageClass::PushConstant, u32_ty);
    let ptr_pc_scalar = b.type_pointer(None, StorageClass::PushConstant, f32_ty);
    let pc_var = b.variable(ptr_pc_struct, None, StorageClass::PushConstant, None);

    CommonIds {
        void,
        fn_ty,
        bool_ty,
        u32_ty,
        f32_ty,
        ptr_in_u32,
        ptr_pc_count,
        ptr_pc_scalar,
        gid_var,
        pc_var,
    }
}

pub(crate) fn declare_ssbo_pair(b: &mut Builder, elem_ty: u32, stride: u32) -> (u32, u32, u32) {
    let rt_arr = b.type_runtime_array(elem_ty);
    b.decorate(
        rt_arr,
        Decoration::ArrayStride,
        [Operand::LiteralBit32(stride)],
    );
    let buf_struct = b.type_struct(vec![rt_arr]);
    b.decorate(buf_struct, Decoration::Block, []);
    b.member_decorate(
        buf_struct,
        0,
        Decoration::Offset,
        [Operand::LiteralBit32(0)],
    );
    let ptr_struct = b.type_pointer(None, StorageClass::StorageBuffer, buf_struct);
    let ptr_elem = b.type_pointer(None, StorageClass::StorageBuffer, elem_ty);
    let var0 = b.variable(ptr_struct, None, StorageClass::StorageBuffer, None);
    b.decorate(var0, Decoration::DescriptorSet, [Operand::LiteralBit32(0)]);
    b.decorate(var0, Decoration::Binding, [Operand::LiteralBit32(0)]);
    let var1 = b.variable(ptr_struct, None, StorageClass::StorageBuffer, None);
    b.decorate(var1, Decoration::DescriptorSet, [Operand::LiteralBit32(0)]);
    b.decorate(var1, Decoration::Binding, [Operand::LiteralBit32(1)]);
    (var0, var1, ptr_elem)
}

fn emit_bounds_preamble(b: &mut Builder, c: &CommonIds, c0_u32: u32) -> Result<(u32, u32), String> {
    let gid_x_ptr = b
        .access_chain(c.ptr_in_u32, None, c.gid_var, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_access), e))?;
    let gid_x = b
        .load(c.u32_ty, None, gid_x_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_load), e))?;
    let n_ptr = b
        .access_chain(c.ptr_pc_count, None, c.pc_var, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_length_access), e))?;
    let n_val = b
        .load(c.u32_ty, None, n_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_length_load), e))?;
    let in_bounds = b
        .u_less_than(c.bool_ty, None, gid_x, n_val)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    let body_lbl = b.id();
    let merge_lbl = b.id();
    b.selection_merge(merge_lbl, SelectionControl::NONE)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(in_bounds, body_lbl, merge_lbl, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(body_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    Ok((gid_x, merge_lbl))
}

fn finish_bounds_and_fn(
    mut b: Builder,
    merge_lbl: u32,
    func: u32,
    gid_var: u32,
    kernel: &GpuKernelSpec,
) -> Result<Vec<u32>, String> {
    b.branch(merge_lbl)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(merge_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    b.ret()
        .map_err(|e| format!(prpl_diag::error_text!(spirv_return), e))?;
    b.end_function()
        .map_err(|e| format!(prpl_diag::error_text!(spirv_end_function), e))?;

    b.entry_point(ExecutionModel::GLCompute, func, &kernel.name, [gid_var]);
    b.execution_mode(func, ExecutionMode::LocalSize, [kernel.local_size_x, 1, 1]);

    let words = b.module().assemble();
    validate_spirv_words(&words)?;
    Ok(words)
}

/// Emit an executable binary SPIR-V 1.3 compute shader via `rspirv` with `PushConstant`
/// bounds checks (`gid.x < n`) and valid `OpEntryPoint` interface variables.
pub fn emit_spirv_words(kernel: &GpuKernelSpec) -> Result<Vec<u32>, String> {
    kernel.validate()?;
    let mut b = Builder::new();
    b.set_version(1, 3);
    b.capability(Capability::Shader);
    if matches!(kernel.kind, GpuKernelKind::AffineI64 { .. }) {
        b.capability(Capability::Int64);
    }
    if matches!(kernel.kind, GpuKernelKind::WarpReduceSumF32) {
        b.capability(Capability::GroupNonUniform);
        b.capability(Capability::GroupNonUniformShuffle);
    }
    b.memory_model(AddressingModel::Logical, MemoryModel::GLSL450);

    let c = declare_common(&mut b);
    let c0_u32 = b.constant_bit32(c.u32_ty, 0);
    let c1_u32 = b.constant_bit32(c.u32_ty, 1);

    match &kernel.kind {
        GpuKernelKind::WebMath(_) => Err(prpl_diag::error_text!(gpu_math_wgsl).to_owned()),
        GpuKernelKind::AffineI64 { scale, bias } => {
            emit_affine_i64_spirv(b, &c, c0_u32, *scale, *bias, kernel)
        }
        GpuKernelKind::SaxpyF32 => emit_saxpy_f32_spirv(b, &c, c0_u32, c1_u32, kernel),
        GpuKernelKind::BinaryArrayF32 { op } => emit_bin_f32_spirv(b, &c, c0_u32, *op, kernel),
        GpuKernelKind::ReduceSumF32 => emit_reduce_sum_f32_spirv(b, &c, c0_u32, c1_u32, kernel),
        GpuKernelKind::WarpReduceSumF32 => {
            emit_warp_reduce_sum_f32_spirv(b, &c, c0_u32, c1_u32, kernel)
        }
    }
}

fn emit_checked_affine_op(
    b: &mut Builder,
    c: &CommonIds,
    types: [u32; 2],
    consts: [u32; 4],
    val: u32,
    bias: i64,
) -> Result<(u32, u32), String> {
    let [i64_ty, pair_ty] = types;
    let [c_scale, c_bias, c63_u32, c_false] = consts;
    let mul_pair = b
        .s_mul_extended(pair_ty, None, val, c_scale)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_imul), e))?;
    let scaled = b
        .composite_extract(i64_ty, None, mul_pair, [0])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_imul), e))?;
    let hi = b
        .composite_extract(i64_ty, None, mul_pair, [1])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_imul), e))?;
    let sign = b
        .shift_right_arithmetic(i64_ty, None, scaled, c63_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_imul), e))?;
    let mul_ovf = b
        .i_not_equal(c.bool_ty, None, hi, sign)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    let res = b
        .i_add(i64_ty, None, scaled, c_bias)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_iadd), e))?;
    let add_ovf = match bias.cmp(&0) {
        std::cmp::Ordering::Greater => b
            .s_less_than(c.bool_ty, None, res, scaled)
            .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?,
        std::cmp::Ordering::Less => b
            .s_greater_than(c.bool_ty, None, res, scaled)
            .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?,
        std::cmp::Ordering::Equal => c_false,
    };
    let ovf = b
        .logical_or(c.bool_ty, None, mul_ovf, add_ovf)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    let no_ovf = b
        .logical_not(c.bool_ty, None, ovf)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    Ok((res, no_ovf))
}

fn emit_conditional_store(
    b: &mut Builder,
    cond: u32,
    out_buf: u32,
    ptr_elem: u32,
    indices: [u32; 2],
    val: u32,
) -> Result<(), String> {
    let (store_lbl, after_lbl) = (b.id(), b.id());
    b.selection_merge(after_lbl, SelectionControl::NONE)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(cond, store_lbl, after_lbl, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(store_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let out_ptr = b
        .access_chain(ptr_elem, None, out_buf, indices)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_output_access), e))?;
    b.store(out_ptr, val, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.branch(after_lbl)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(after_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    Ok(())
}

fn emit_affine_i64_spirv(
    mut b: Builder,
    c: &CommonIds,
    c0_u32: u32,
    scale: i64,
    bias: i64,
    kernel: &GpuKernelSpec,
) -> Result<Vec<u32>, String> {
    let i64_ty = b.type_int(64, 1);
    let pair_ty = b.type_struct(vec![i64_ty, i64_ty]);
    let (in_buf, out_buf, ptr_elem) = declare_ssbo_pair(&mut b, i64_ty, 8);
    let c_scale = b.constant_bit64(i64_ty, scale.cast_unsigned());
    let c_bias = b.constant_bit64(i64_ty, bias.cast_unsigned());
    let c63_u32 = b.constant_bit32(c.u32_ty, 63);
    let c_false = b.constant_false(c.bool_ty);

    let func = b
        .begin_function(c.void, None, FunctionControl::NONE, c.fn_ty)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_function), e))?;
    b.begin_block(None)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_block), e))?;

    let (gid_x, merge_lbl) = emit_bounds_preamble(&mut b, c, c0_u32)?;
    let in_ptr = b
        .access_chain(ptr_elem, None, in_buf, [c0_u32, gid_x])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_input_access), e))?;
    let val = b
        .load(i64_ty, None, in_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_input_load), e))?;
    let (res, no_ovf) = emit_checked_affine_op(
        &mut b,
        c,
        [i64_ty, pair_ty],
        [c_scale, c_bias, c63_u32, c_false],
        val,
        bias,
    )?;
    emit_conditional_store(&mut b, no_ovf, out_buf, ptr_elem, [c0_u32, gid_x], res)?;

    finish_bounds_and_fn(b, merge_lbl, func, c.gid_var, kernel)
}

fn emit_saxpy_f32_spirv(
    mut b: Builder,
    c: &CommonIds,
    c0_u32: u32,
    c1_u32: u32,
    kernel: &GpuKernelSpec,
) -> Result<Vec<u32>, String> {
    let (x_buf, y_buf, ptr_elem) = declare_ssbo_pair(&mut b, c.f32_ty, 4);

    let func = b
        .begin_function(c.void, None, FunctionControl::NONE, c.fn_ty)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_function), e))?;
    b.begin_block(None)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_block), e))?;

    let (gid_x, merge_lbl) = emit_bounds_preamble(&mut b, c, c0_u32)?;
    let a_ptr = b
        .access_chain(c.ptr_pc_scalar, None, c.pc_var, [c1_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_factor_access), e))?;
    let a_val = b
        .load(c.f32_ty, None, a_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_factor_load), e))?;
    let x_ptr = b
        .access_chain(ptr_elem, None, x_buf, [c0_u32, gid_x])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_access), e))?;
    let x_val = b
        .load(c.f32_ty, None, x_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    let y_ptr = b
        .access_chain(ptr_elem, None, y_buf, [c0_u32, gid_x])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_access), e))?;
    let y_val = b
        .load(c.f32_ty, None, y_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_load), e))?;
    let prod = b
        .f_mul(c.f32_ty, None, a_val, x_val)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fmul), e))?;
    let res = b
        .f_add(c.f32_ty, None, prod, y_val)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fadd), e))?;
    b.store(y_ptr, res, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_store), e))?;

    finish_bounds_and_fn(b, merge_lbl, func, c.gid_var, kernel)
}

fn emit_bin_f32_spirv(
    mut b: Builder,
    c: &CommonIds,
    c0_u32: u32,
    op: GpuBinOp,
    kernel: &GpuKernelSpec,
) -> Result<Vec<u32>, String> {
    let (x_buf, y_buf, ptr_elem) = declare_ssbo_pair(&mut b, c.f32_ty, 4);

    let func = b
        .begin_function(c.void, None, FunctionControl::NONE, c.fn_ty)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_function), e))?;
    b.begin_block(None)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_block), e))?;

    let (gid_x, merge_lbl) = emit_bounds_preamble(&mut b, c, c0_u32)?;
    let x_ptr = b
        .access_chain(ptr_elem, None, x_buf, [c0_u32, gid_x])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_access), e))?;
    let x_val = b
        .load(c.f32_ty, None, x_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    let y_ptr = b
        .access_chain(ptr_elem, None, y_buf, [c0_u32, gid_x])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_access), e))?;
    let y_val = b
        .load(c.f32_ty, None, y_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_load), e))?;
    let res = match op {
        GpuBinOp::Add => b.f_add(c.f32_ty, None, y_val, x_val),
        GpuBinOp::Sub => b.f_sub(c.f32_ty, None, y_val, x_val),
        GpuBinOp::Mul => b.f_mul(c.f32_ty, None, y_val, x_val),
    }
    .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;
    b.store(y_ptr, res, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_store), e))?;

    finish_bounds_and_fn(b, merge_lbl, func, c.gid_var, kernel)
}

/// Encode a compiled SPIR-V shader into little-endian `.spv` bytes for `spirv-val` / Vulkan.
pub fn emit_spirv_bytes(kernel: &GpuKernelSpec) -> Result<Vec<u8>, String> {
    let words = emit_spirv_words(kernel)?;
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    Ok(bytes)
}

/// Structural SPIR-V binary validator checking header magic, version, ID bound, reserved word,
/// instruction framing, required section opcodes, and entry-point ID bounds.
pub fn validate_spirv_words(words: &[u32]) -> Result<(), String> {
    if words.len() < 5 || words[0] != SPIRV_MAGIC {
        return Err(prpl_diag::error_text!(invalid_spirv_header).to_owned());
    }
    let major = (words[1] >> 16) & 0xff;
    let minor = (words[1] >> 8) & 0xff;
    if major != 1 || minor > 6 {
        return Err(format!(prpl_diag::error_text!(spirv_version), major, minor));
    }
    let bound = words[3];
    if bound == 0 {
        return Err(prpl_diag::error_text!(spirv_id_bound).to_owned());
    }
    if words[4] != 0 {
        return Err(prpl_diag::error_text!(spirv_schema).to_owned());
    }
    validate_compute_instructions(&words[5..], bound)
}

fn validate_compute_instructions(mut stream: &[u32], bound: u32) -> Result<(), String> {
    use rspirv::spirv::Op;
    let mut sections = std::collections::BTreeSet::new();
    let mut pos = 5;
    while let Some(&first) = stream.first() {
        let count = (first >> 16) as usize;
        let instruction = stream
            .get(..count)
            .filter(|words| !words.is_empty())
            .ok_or_else(|| format!(prpl_diag::error_text!(spirv_instruction), pos))?;
        let opcode = Op::from_u32(first & 0xffff);
        match opcode {
            Some(Op::EntryPoint) => check_function_id(
                instruction,
                4,
                2,
                bound,
                prpl_diag::error_text!(spirv_entry_function),
            )?,
            Some(Op::ExecutionMode) => check_function_id(
                instruction,
                3,
                1,
                bound,
                prpl_diag::error_text!(spirv_execution_entry),
            )?,
            Some(Op::Function) => check_function_id(
                instruction,
                5,
                2,
                bound,
                prpl_diag::error_text!(spirv_function_result),
            )?,
            _ => {}
        }
        if let Some(op) = opcode {
            sections.insert(op);
        }
        stream = &stream[count..];
        pos += count;
    }
    let required = [
        Op::Capability,
        Op::MemoryModel,
        Op::EntryPoint,
        Op::ExecutionMode,
        Op::Function,
        Op::FunctionEnd,
    ];
    if required.iter().all(|op| sections.contains(op)) {
        Ok(())
    } else {
        Err(prpl_diag::error_text!(incomplete_spirv_module).to_owned())
    }
}

fn check_function_id(
    words: &[u32],
    minimum: usize,
    index: usize,
    bound: u32,
    message: &str,
) -> Result<(), String> {
    if words.len() >= minimum && (1..bound).contains(&words[index]) {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}
