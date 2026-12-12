//! Binary SPIR-V 1.3 compute shader codegen & structural validator (`Task 15.8`, `S-L3-5`).

use crate::{GpuBinOp, GpuKernelKind, GpuKernelSpec, SPIRV_MAGIC};
use rspirv::binary::Assemble;
use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{
    AddressingModel, BuiltIn, Capability, Decoration, ExecutionMode, ExecutionModel,
    FunctionControl, MemoryModel, SelectionControl, StorageClass,
};

struct CommonIds {
    void: u32,
    fn_ty: u32,
    bool_ty: u32,
    u32_ty: u32,
    f32_ty: u32,
    ptr_in_u32: u32,
    ptr_pc_count: u32,
    ptr_pc_scalar: u32,
    gid_var: u32,
    pc_var: u32,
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

fn declare_ssbo_pair(b: &mut Builder, elem_ty: u32, stride: u32) -> (u32, u32, u32) {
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
        .map_err(|e| format!("rspirv gid access: {e}"))?;
    let gid_x = b
        .load(c.u32_ty, None, gid_x_ptr, None, [])
        .map_err(|e| format!("rspirv gid load: {e}"))?;
    let n_ptr = b
        .access_chain(c.ptr_pc_count, None, c.pc_var, [c0_u32])
        .map_err(|e| format!("rspirv push-constant n access: {e}"))?;
    let n_val = b
        .load(c.u32_ty, None, n_ptr, None, [])
        .map_err(|e| format!("rspirv push-constant n load: {e}"))?;
    let in_bounds = b
        .u_less_than(c.bool_ty, None, gid_x, n_val)
        .map_err(|e| format!("rspirv bounds cmp: {e}"))?;
    let body_lbl = b.id();
    let merge_lbl = b.id();
    b.selection_merge(merge_lbl, SelectionControl::NONE)
        .map_err(|e| format!("rspirv selection_merge: {e}"))?;
    b.branch_conditional(in_bounds, body_lbl, merge_lbl, [])
        .map_err(|e| format!("rspirv branch_conditional: {e}"))?;
    b.begin_block(Some(body_lbl))
        .map_err(|e| format!("rspirv begin body block: {e}"))?;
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
        .map_err(|e| format!("rspirv branch merge: {e}"))?;
    b.begin_block(Some(merge_lbl))
        .map_err(|e| format!("rspirv begin merge block: {e}"))?;
    b.ret().map_err(|e| format!("rspirv ret: {e}"))?;
    b.end_function()
        .map_err(|e| format!("rspirv end_function: {e}"))?;

    b.entry_point(ExecutionModel::GLCompute, func, &kernel.name, [gid_var]);
    b.execution_mode(func, ExecutionMode::LocalSize, [kernel.local_size_x, 1, 1]);

    let words = b.module().assemble();
    validate_spirv_words(&words)?;
    Ok(words)
}

/// Emit an executable binary SPIR-V 1.3 compute shader via `rspirv` with `PushConstant`
/// bounds checks (`gid.x < n`) and valid `OpEntryPoint` interface variables.
pub fn emit_spirv_words(kernel: &GpuKernelSpec) -> Result<Vec<u32>, String> {
    if kernel.name.is_empty() || kernel.local_size_x == 0 {
        return Err("invalid GPU kernel specification".to_owned());
    }
    let mut b = Builder::new();
    b.set_version(1, 3);
    b.capability(Capability::Shader);
    if matches!(kernel.kind, GpuKernelKind::AffineI64 { .. }) {
        b.capability(Capability::Int64);
    }
    b.memory_model(AddressingModel::Logical, MemoryModel::GLSL450);

    let c = declare_common(&mut b);
    let c0_u32 = b.constant_bit32(c.u32_ty, 0);
    let c1_u32 = b.constant_bit32(c.u32_ty, 1);

    match &kernel.kind {
        GpuKernelKind::AffineI64 { scale, bias } => {
            emit_affine_i64_spirv(b, &c, c0_u32, *scale, *bias, kernel)
        }
        GpuKernelKind::SaxpyF32 => emit_saxpy_f32_spirv(b, &c, c0_u32, c1_u32, kernel),
        GpuKernelKind::BinaryArrayF32 { op } => emit_bin_f32_spirv(b, &c, c0_u32, *op, kernel),
    }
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
    let (in_buf, out_buf, ptr_elem) = declare_ssbo_pair(&mut b, i64_ty, 8);
    let c_scale = b.constant_bit64(i64_ty, scale.cast_unsigned());
    let c_bias = b.constant_bit64(i64_ty, bias.cast_unsigned());

    let func = b
        .begin_function(c.void, None, FunctionControl::NONE, c.fn_ty)
        .map_err(|e| format!("rspirv begin_function: {e}"))?;
    b.begin_block(None)
        .map_err(|e| format!("rspirv begin_block: {e}"))?;

    let (gid_x, merge_lbl) = emit_bounds_preamble(&mut b, c, c0_u32)?;
    let in_ptr = b
        .access_chain(ptr_elem, None, in_buf, [c0_u32, gid_x])
        .map_err(|e| format!("rspirv in access: {e}"))?;
    let val = b
        .load(i64_ty, None, in_ptr, None, [])
        .map_err(|e| format!("rspirv in load: {e}"))?;
    let scaled = b
        .i_mul(i64_ty, None, val, c_scale)
        .map_err(|e| format!("rspirv imul: {e}"))?;
    let res = b
        .i_add(i64_ty, None, scaled, c_bias)
        .map_err(|e| format!("rspirv iadd: {e}"))?;
    let out_ptr = b
        .access_chain(ptr_elem, None, out_buf, [c0_u32, gid_x])
        .map_err(|e| format!("rspirv out access: {e}"))?;
    b.store(out_ptr, res, None, [])
        .map_err(|e| format!("rspirv store: {e}"))?;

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
        .map_err(|e| format!("rspirv begin_function: {e}"))?;
    b.begin_block(None)
        .map_err(|e| format!("rspirv begin_block: {e}"))?;

    let (gid_x, merge_lbl) = emit_bounds_preamble(&mut b, c, c0_u32)?;
    let a_ptr = b
        .access_chain(c.ptr_pc_scalar, None, c.pc_var, [c1_u32])
        .map_err(|e| format!("rspirv pc a access: {e}"))?;
    let a_val = b
        .load(c.f32_ty, None, a_ptr, None, [])
        .map_err(|e| format!("rspirv pc a load: {e}"))?;
    let x_ptr = b
        .access_chain(ptr_elem, None, x_buf, [c0_u32, gid_x])
        .map_err(|e| format!("rspirv x access: {e}"))?;
    let x_val = b
        .load(c.f32_ty, None, x_ptr, None, [])
        .map_err(|e| format!("rspirv x load: {e}"))?;
    let y_ptr = b
        .access_chain(ptr_elem, None, y_buf, [c0_u32, gid_x])
        .map_err(|e| format!("rspirv y access: {e}"))?;
    let y_val = b
        .load(c.f32_ty, None, y_ptr, None, [])
        .map_err(|e| format!("rspirv y load: {e}"))?;
    let prod = b
        .f_mul(c.f32_ty, None, a_val, x_val)
        .map_err(|e| format!("rspirv fmul: {e}"))?;
    let res = b
        .f_add(c.f32_ty, None, prod, y_val)
        .map_err(|e| format!("rspirv fadd: {e}"))?;
    b.store(y_ptr, res, None, [])
        .map_err(|e| format!("rspirv y store: {e}"))?;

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
        .map_err(|e| format!("rspirv begin_function: {e}"))?;
    b.begin_block(None)
        .map_err(|e| format!("rspirv begin_block: {e}"))?;

    let (gid_x, merge_lbl) = emit_bounds_preamble(&mut b, c, c0_u32)?;
    let x_ptr = b
        .access_chain(ptr_elem, None, x_buf, [c0_u32, gid_x])
        .map_err(|e| format!("rspirv x access: {e}"))?;
    let x_val = b
        .load(c.f32_ty, None, x_ptr, None, [])
        .map_err(|e| format!("rspirv x load: {e}"))?;
    let y_ptr = b
        .access_chain(ptr_elem, None, y_buf, [c0_u32, gid_x])
        .map_err(|e| format!("rspirv y access: {e}"))?;
    let y_val = b
        .load(c.f32_ty, None, y_ptr, None, [])
        .map_err(|e| format!("rspirv y load: {e}"))?;
    let res = match op {
        GpuBinOp::Add => b.f_add(c.f32_ty, None, y_val, x_val),
        GpuBinOp::Sub => b.f_sub(c.f32_ty, None, y_val, x_val),
        GpuBinOp::Mul => b.f_mul(c.f32_ty, None, y_val, x_val),
    }
    .map_err(|e| format!("rspirv fbinop: {e}"))?;
    b.store(y_ptr, res, None, [])
        .map_err(|e| format!("rspirv y store: {e}"))?;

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
        return Err("invalid SPIR-V magic header".to_owned());
    }
    let major = (words[1] >> 16) & 0xff;
    let minor = (words[1] >> 8) & 0xff;
    if major != 1 || minor > 6 {
        return Err(format!("unsupported SPIR-V version {major}.{minor}"));
    }
    let bound = words[3];
    if bound == 0 {
        return Err("SPIR-V ID bound must be non-zero".to_owned());
    }
    if words[4] != 0 {
        return Err("SPIR-V reserved schema word must be 0".to_owned());
    }
    let (mut has_cap, mut has_mem, mut has_ep, mut has_exec_mode, mut has_fn, mut has_fn_end) =
        (false, false, false, false, false, false);
    let mut pos = 5;
    while pos < words.len() {
        let word = words[pos];
        let word_count = (word >> 16) as usize;
        let opcode = word & 0xffff;
        if word_count == 0 || pos + word_count > words.len() {
            return Err(format!("malformed SPIR-V instruction at word {pos}"));
        }
        match opcode {
            17 => has_cap = true, // OpCapability
            14 => has_mem = true, // OpMemoryModel
            15 => {
                // OpEntryPoint: word 2 is entry-point function ID
                if word_count < 4 || words[pos + 2] == 0 || words[pos + 2] >= bound {
                    return Err("invalid OpEntryPoint function ID".to_owned());
                }
                has_ep = true;
            }
            16 => {
                // OpExecutionMode: word 1 is entry-point function ID
                if word_count < 3 || words[pos + 1] == 0 || words[pos + 1] >= bound {
                    return Err("invalid OpExecutionMode entry-point ID".to_owned());
                }
                has_exec_mode = true;
            }
            54 => {
                // OpFunction: word 2 is result ID
                if word_count < 5 || words[pos + 2] == 0 || words[pos + 2] >= bound {
                    return Err("invalid OpFunction result ID".to_owned());
                }
                has_fn = true;
            }
            56 => has_fn_end = true, // OpFunctionEnd
            _ => {}
        }
        pos += word_count;
    }
    if !(has_cap && has_mem && has_ep && has_exec_mode && has_fn && has_fn_end) {
        return Err(
            "SPIR-V module missing required capability/model/entry/function ops".to_owned(),
        );
    }
    Ok(())
}
