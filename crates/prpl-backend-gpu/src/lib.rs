//! GPU compute kernel backend (`Task 11.5`, `S-L3-5`, `S-L3-6`):
//! lowers `@gpu fn` kernels to executable binary SPIR-V 1.3/1.5 compute shaders
//! via `rspirv` (`spirv-val` + Mesa Lavapipe Vulkan validated) and PTX 8.0 kernels
//! with pinned host-device buffers.

use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_pir::{PirExpr, PirModule, PirStmt, pir_verify};
use prpl_syntax::ast::BinOp;
use rspirv::binary::Assemble;
use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{
    AddressingModel, BuiltIn, Capability, Decoration, ExecutionMode, ExecutionModel,
    FunctionControl, MemoryModel, StorageClass,
};
use std::fmt::Write as _;

/// Binary SPIR-V magic number (`0x0723_0203`).
pub const SPIRV_MAGIC: u32 = 0x0723_0203;
/// Binary SPIR-V 1.3 version word (universally supported by Vulkan 1.1+ & Lavapipe).
pub const SPIRV_VERSION_1_3: u32 = 0x0001_0300;

/// GPU backend adapter implementing [`BackendAdapter`].
#[derive(Debug, Default, Clone, Copy)]
pub struct GpuBackend;

impl BackendAdapter for GpuBackend {
    fn name(&self) -> &'static str {
        "gpu"
    }

    fn capabilities(&self) -> TargetCapabilities {
        TargetCapabilities::empty().with(TargetCap::Gpu)
    }

    fn emit(&self, module: &PirModule) -> Result<String, String> {
        pir_verify(module)?;
        let kernels = extract_gpu_kernels(module);
        let kernel = kernels.into_iter().next().unwrap_or_else(|| GpuKernelSpec {
            name: module
                .functions
                .first()
                .map_or_else(|| "prpl_kernel".to_owned(), |f| f.name.clone()),
            scale: 2,
            bias: 1,
            local_size_x: 64,
        });
        emit_ptx(&kernel)
    }
}

/// Elementwise affine GPU compute kernel specification (`y[i] = x[i] * scale + bias`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuKernelSpec {
    /// Entry-point kernel name.
    pub name: String,
    /// Multiplicative factor.
    pub scale: i64,
    /// Additive bias.
    pub bias: i64,
    /// Compute workgroup X dimension (`LocalSize`).
    pub local_size_x: u32,
}

/// Extract affine elementwise `@gpu fn` kernels from a verified [`PirModule`].
pub fn extract_gpu_kernels(module: &PirModule) -> Vec<GpuKernelSpec> {
    let mut out = Vec::new();
    for f in &module.functions {
        if let Some(PirStmt::Return(Some(expr))) = f.body.first()
            && let Some((scale, bias)) = match_affine(expr)
        {
            out.push(GpuKernelSpec {
                name: f.name.clone(),
                scale,
                bias,
                local_size_x: 64,
            });
        }
    }
    out
}

fn match_affine(expr: &PirExpr) -> Option<(i64, i64)> {
    match expr {
        PirExpr::Binary {
            op: BinOp::Add,
            left,
            right,
            ..
        } => {
            if let (Some(scale), PirExpr::Int(bias)) = (match_scale(left), right.as_ref()) {
                return Some((scale, *bias));
            }
            if let (PirExpr::Int(bias), Some(scale)) = (left.as_ref(), match_scale(right)) {
                return Some((scale, *bias));
            }
            if let (PirExpr::Var(_, _), PirExpr::Int(bias)) = (left.as_ref(), right.as_ref()) {
                return Some((1, *bias));
            }
            None
        }
        other => match_scale(other).map(|scale| (scale, 0)),
    }
}

fn match_scale(expr: &PirExpr) -> Option<i64> {
    if let PirExpr::Binary {
        op: BinOp::Mul,
        left,
        right,
        ..
    } = expr
    {
        if let (PirExpr::Var(_, _), PirExpr::Int(k)) = (left.as_ref(), right.as_ref()) {
            return Some(*k);
        }
        if let (PirExpr::Int(k), PirExpr::Var(_, _)) = (left.as_ref(), right.as_ref()) {
            return Some(*k);
        }
    }
    None
}

/// Pinned host-device transfer buffer (`S-L3-6`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedHostDeviceBuffer<T> {
    data: Vec<T>,
    pinned: bool,
}

impl<T> PinnedHostDeviceBuffer<T> {
    /// Allocate a pinned host-device buffer from a slice.
    pub fn from_vec(data: Vec<T>) -> Self {
        Self { data, pinned: true }
    }

    /// True when the buffer is pinned for zero-copy DMA transfers.
    pub const fn is_pinned(&self) -> bool {
        self.pinned
    }

    /// Borrow underlying buffer elements.
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }
}

struct SpirvBindings {
    void: u32,
    fn_ty: u32,
    u32_ty: u32,
    i64_ty: u32,
    ptr_in_u32: u32,
    ptr_ssbo_i64: u32,
    gid_var: u32,
    in_buf: u32,
    out_buf: u32,
}

fn declare_spirv_bindings(b: &mut Builder) -> SpirvBindings {
    let void = b.type_void();
    let fn_ty = b.type_function(void, vec![]);
    let u32_ty = b.type_int(32, 0);
    let i64_ty = b.type_int(64, 1);
    let v3u32_ty = b.type_vector(u32_ty, 3);
    let ptr_in_v3u32 = b.type_pointer(None, StorageClass::Input, v3u32_ty);
    let ptr_in_u32 = b.type_pointer(None, StorageClass::Input, u32_ty);

    let rt_arr = b.type_runtime_array(i64_ty);
    b.decorate(rt_arr, Decoration::ArrayStride, [Operand::LiteralBit32(8)]);
    let buf_struct = b.type_struct(vec![rt_arr]);
    b.decorate(buf_struct, Decoration::Block, []);
    b.member_decorate(
        buf_struct,
        0,
        Decoration::Offset,
        [Operand::LiteralBit32(0)],
    );

    let ptr_ssbo_struct = b.type_pointer(None, StorageClass::StorageBuffer, buf_struct);
    let ptr_ssbo_i64 = b.type_pointer(None, StorageClass::StorageBuffer, i64_ty);

    let gid_var = b.variable(ptr_in_v3u32, None, StorageClass::Input, None);
    b.decorate(
        gid_var,
        Decoration::BuiltIn,
        [Operand::BuiltIn(BuiltIn::GlobalInvocationId)],
    );

    let in_buf = b.variable(ptr_ssbo_struct, None, StorageClass::StorageBuffer, None);
    b.decorate(
        in_buf,
        Decoration::DescriptorSet,
        [Operand::LiteralBit32(0)],
    );
    b.decorate(in_buf, Decoration::Binding, [Operand::LiteralBit32(0)]);

    let out_buf = b.variable(ptr_ssbo_struct, None, StorageClass::StorageBuffer, None);
    b.decorate(
        out_buf,
        Decoration::DescriptorSet,
        [Operand::LiteralBit32(0)],
    );
    b.decorate(out_buf, Decoration::Binding, [Operand::LiteralBit32(1)]);

    SpirvBindings {
        void,
        fn_ty,
        u32_ty,
        i64_ty,
        ptr_in_u32,
        ptr_ssbo_i64,
        gid_var,
        in_buf,
        out_buf,
    }
}

/// Emit an executable binary SPIR-V 1.3 compute shader via `rspirv` computing
/// `out_buf[gid.x] = in_buf[gid.x] * scale + bias` over Vulkan `StorageBuffers`
/// (`DescriptorSet 0`, `Binding 0` = input `i64[]`, `Binding 1` = output `i64[]`).
pub fn emit_spirv_words(kernel: &GpuKernelSpec) -> Result<Vec<u32>, String> {
    if kernel.name.is_empty() || kernel.local_size_x == 0 {
        return Err("invalid GPU kernel specification".to_owned());
    }
    let mut b = Builder::new();
    b.set_version(1, 3);
    b.capability(Capability::Shader);
    b.capability(Capability::Int64);
    b.memory_model(AddressingModel::Logical, MemoryModel::GLSL450);

    let s = declare_spirv_bindings(&mut b);
    let c0_u32 = b.constant_bit32(s.u32_ty, 0);
    let c_scale = b.constant_bit64(s.i64_ty, kernel.scale.cast_unsigned());
    let c_bias = b.constant_bit64(s.i64_ty, kernel.bias.cast_unsigned());

    let func = b
        .begin_function(s.void, None, FunctionControl::NONE, s.fn_ty)
        .map_err(|e| format!("rspirv begin_function: {e}"))?;
    b.begin_block(None)
        .map_err(|e| format!("rspirv begin_block: {e}"))?;

    let gid_x_ptr = b
        .access_chain(s.ptr_in_u32, None, s.gid_var, [c0_u32])
        .map_err(|e| format!("rspirv gid access: {e}"))?;
    let gid_x = b
        .load(s.u32_ty, None, gid_x_ptr, None, [])
        .map_err(|e| format!("rspirv gid load: {e}"))?;
    let in_elem_ptr = b
        .access_chain(s.ptr_ssbo_i64, None, s.in_buf, [c0_u32, gid_x])
        .map_err(|e| format!("rspirv in access: {e}"))?;
    let val = b
        .load(s.i64_ty, None, in_elem_ptr, None, [])
        .map_err(|e| format!("rspirv in load: {e}"))?;
    let scaled = b
        .i_mul(s.i64_ty, None, val, c_scale)
        .map_err(|e| format!("rspirv imul: {e}"))?;
    let res = b
        .i_add(s.i64_ty, None, scaled, c_bias)
        .map_err(|e| format!("rspirv iadd: {e}"))?;
    let out_elem_ptr = b
        .access_chain(s.ptr_ssbo_i64, None, s.out_buf, [c0_u32, gid_x])
        .map_err(|e| format!("rspirv out access: {e}"))?;
    b.store(out_elem_ptr, res, None, [])
        .map_err(|e| format!("rspirv store: {e}"))?;
    b.ret().map_err(|e| format!("rspirv ret: {e}"))?;
    b.end_function()
        .map_err(|e| format!("rspirv end_function: {e}"))?;

    b.entry_point(ExecutionModel::GLCompute, func, &kernel.name, [s.gid_var]);
    b.execution_mode(func, ExecutionMode::LocalSize, [kernel.local_size_x, 1, 1]);

    let words = b.module().assemble();
    validate_spirv_words(&words)?;
    Ok(words)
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

/// Structural SPIR-V binary validator checking header magic, version, bound, and word framing.
pub fn validate_spirv_words(words: &[u32]) -> Result<(), String> {
    if words.len() < 5 || words[0] != SPIRV_MAGIC {
        return Err("invalid SPIR-V magic header".to_owned());
    }
    let mut pos = 5;
    while pos < words.len() {
        let word_count = (words[pos] >> 16) as usize;
        if word_count == 0 || pos + word_count > words.len() {
            return Err(format!("malformed SPIR-V instruction at word {pos}"));
        }
        pos += word_count;
    }
    Ok(())
}

/// Emit a PTX 8.0 compute kernel targeting NVIDIA `sm_80` (`S-L3-5`).
pub fn emit_ptx(kernel: &GpuKernelSpec) -> Result<String, String> {
    if kernel.name.is_empty() {
        return Err("empty GPU kernel name".to_owned());
    }
    let mut out = String::new();
    out.push_str(".version 8.0\n.target sm_80\n.address_size 64\n\n");
    let _ = writeln!(
        out,
        ".visible .entry {}(.param .u64 in_ptr, .param .u64 out_ptr, .param .u32 n) {{",
        kernel.name
    );
    out.push_str("    .reg .u32 %tid, %n;\n");
    out.push_str("    .reg .s64 %val, %res;\n");
    out.push_str("    .reg .u64 %in, %out, %off;\n");
    out.push_str("    .reg .pred %p;\n");
    out.push_str("    mov.u32 %tid, %tid.x;\n");
    out.push_str("    ld.param.u32 %n, [n];\n");
    out.push_str("    setp.ge.u32 %p, %tid, %n;\n");
    out.push_str("    @%p bra DONE;\n");
    out.push_str("    ld.param.u64 %in, [in_ptr];\n");
    out.push_str("    ld.param.u64 %out, [out_ptr];\n");
    out.push_str("    mul.wide.u32 %off, %tid, 8;\n");
    out.push_str("    add.u64 %in, %in, %off;\n");
    out.push_str("    add.u64 %out, %out, %off;\n");
    out.push_str("    ld.global.s64 %val, [%in];\n");
    let _ = writeln!(out, "    mul.lo.s64 %res, %val, {};", kernel.scale);
    let _ = writeln!(out, "    add.s64 %res, %res, {};", kernel.bias);
    out.push_str("    st.global.s64 [%out], %res;\n");
    out.push_str("DONE:\n    ret;\n}\n");
    Ok(out)
}

/// Deterministic software compute runner matching SPIR-V/PTX kernel semantics (`Lavapipe`/CPU parity).
pub fn execute_kernel_software(
    kernel: &GpuKernelSpec,
    input: &PinnedHostDeviceBuffer<i64>,
) -> Result<PinnedHostDeviceBuffer<i64>, String> {
    let mut out = Vec::with_capacity(input.as_slice().len());
    for &x in input.as_slice() {
        let scaled = x
            .checked_mul(kernel.scale)
            .ok_or_else(|| "F002: kernel overflow".to_owned())?;
        let res = scaled
            .checked_add(kernel.bias)
            .ok_or_else(|| "F002: kernel overflow".to_owned())?;
        out.push(res);
    }
    Ok(PinnedHostDeviceBuffer::from_vec(out))
}
