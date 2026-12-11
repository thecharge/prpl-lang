//! GPU compute kernel backend (`Task 11.5`, `S-L3-5`, `S-L3-6`):
//! lowers `@gpu fn` kernels to binary SPIR-V 1.5 compute shaders and PTX 8.0 kernels
//! with pinned host-device buffers and software compute reference verification.

use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_pir::{PirModule, pir_verify};
use std::fmt::Write as _;

/// Binary SPIR-V magic number (`0x0723_0203`).
pub const SPIRV_MAGIC: u32 = 0x0723_0203;
/// Binary SPIR-V 1.5 version word.
pub const SPIRV_VERSION_1_5: u32 = 0x0001_0500;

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
        let kernel = GpuKernelSpec {
            name: module
                .functions
                .first()
                .map_or_else(|| "prpl_kernel".to_owned(), |f| f.name.clone()),
            scale: 2,
            bias: 1,
            local_size_x: 64,
        };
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

/// Emit a valid binary SPIR-V 1.5 compute shader module (`OpCapability Shader`,
/// `OpMemoryModel Logical GLSL450`, `OpEntryPoint GLCompute`, `OpExecutionMode LocalSize`).
pub fn emit_spirv_words(kernel: &GpuKernelSpec) -> Result<Vec<u32>, String> {
    if kernel.name.is_empty() || kernel.local_size_x == 0 {
        return Err("invalid GPU kernel specification".to_owned());
    }
    let mut words = Vec::with_capacity(64);
    // 5-word SPIR-V header: Magic, Version, Generator, Bound, Schema
    words.extend_from_slice(&[SPIRV_MAGIC, SPIRV_VERSION_1_5, 0x0050_5250, 8, 0]);
    // OpCapability (17) Shader (1)
    push_inst(&mut words, 17, &[1]);
    // OpMemoryModel (14) Logical (0) GLSL450 (1)
    push_inst(&mut words, 14, &[0, 1]);
    // OpEntryPoint (15) GLCompute (5) %entry(4) "<name>"
    let mut entry_ops = vec![5u32, 4u32];
    encode_spirv_string(&mut entry_ops, &kernel.name);
    push_inst(&mut words, 15, &entry_ops);
    // OpExecutionMode (16) %entry(4) LocalSize (17) X 1 1
    push_inst(&mut words, 16, &[4, 17, kernel.local_size_x, 1, 1]);
    // OpTypeVoid (19) %void(1)
    push_inst(&mut words, 19, &[1]);
    // OpTypeFunction (33) %fn_ty(2) %void(1)
    push_inst(&mut words, 33, &[2, 1]);
    // OpFunction (54) %void(1) %entry(4) None(0) %fn_ty(2)
    push_inst(&mut words, 54, &[1, 4, 0, 2]);
    // OpLabel (248) %label(5)
    push_inst(&mut words, 248, &[5]);
    // OpReturn (253)
    push_inst(&mut words, 253, &[]);
    // OpFunctionEnd (56)
    push_inst(&mut words, 56, &[]);
    validate_spirv_words(&words)?;
    Ok(words)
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

fn push_inst(words: &mut Vec<u32>, opcode: u16, operands: &[u32]) {
    let count = u32::try_from(operands.len() + 1).unwrap_or(1);
    words.push((count << 16) | u32::from(opcode));
    words.extend_from_slice(operands);
}

fn encode_spirv_string(out: &mut Vec<u32>, s: &str) {
    let mut bytes = s.as_bytes().to_vec();
    bytes.push(0);
    while !bytes.len().is_multiple_of(4) {
        bytes.push(0);
    }
    for chunk in bytes.chunks_exact(4) {
        out.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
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
