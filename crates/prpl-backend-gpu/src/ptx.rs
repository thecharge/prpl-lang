//! PTX module targets shared by the standalone, facade and CLI emitters.

use crate::{GpuBinOp, GpuKernelKind, GpuKernelSpec};
use std::fmt::Write as _;

/// Only registered ISA and architecture pairs can be selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PtxTarget {
    /// Preserve the original standalone module format.
    #[default]
    Sm52,
    /// Ampere with PTX 8.0.
    Sm80,
}

impl PtxTarget {
    /// Resolve a user's explicit architecture without guessing a compatible device.
    pub fn select(arch: Option<&str>) -> Result<Self, String> {
        let Some(name) = arch else {
            return Ok(Self::default());
        };
        [Self::Sm52, Self::Sm80]
            .into_iter()
            .find(|t| t.arch() == name)
            .ok_or_else(|| format!(prpl_diag::error_text!(ptx_arch), name))
    }

    /// Architecture encoded in the module header.
    pub const fn arch(self) -> &'static str {
        match self {
            Self::Sm52 => "sm_52",
            Self::Sm80 => "sm_80",
        }
    }

    /// PTX language revision.
    pub const fn version(self) -> &'static str {
        match self {
            Self::Sm52 => "7.0",
            Self::Sm80 => "8.0",
        }
    }

    /// Generate one module header regardless of the number of kernels.
    pub fn emit(self, kernels: &[GpuKernelSpec]) -> Result<String, String> {
        if kernels.is_empty() {
            return Err(prpl_diag::error_text!(no_gpu_kernel).to_owned());
        }
        let mut out = format!(
            ".version {}\n.target {}\n.address_size 64\n",
            self.version(),
            self.arch()
        );
        for kernel in kernels {
            out.push('\n');
            emit_ptx_entry(&mut out, kernel)?;
        }
        Ok(out)
    }
}

/// Emit one kernel for the default target.
pub fn emit_ptx(kernel: &GpuKernelSpec) -> Result<String, String> {
    PtxTarget::default().emit(std::slice::from_ref(kernel))
}

/// Emit a single PTX `.visible .entry` kernel definition without a module header.
pub fn emit_ptx_entry(out: &mut String, kernel: &GpuKernelSpec) -> Result<(), String> {
    kernel.validate()?;
    let entry = kernel.safe_entry_name();
    let params = kernel.kind.declaration(crate::Parameter::ptx);
    let mut body = String::new();
    match &kernel.kind {
        GpuKernelKind::WebMath(_) => return Err(prpl_diag::error_text!(gpu_math_wgsl).to_owned()),
        GpuKernelKind::AffineI64 { scale, bias } => {
            emit_affine_i64_ptx(&mut body, kernel, *scale, *bias);
        }
        GpuKernelKind::SaxpyF32 => emit_saxpy_f32_ptx(&mut body, kernel),
        GpuKernelKind::BinaryArrayF32 { op } => emit_bin_f32_ptx(&mut body, kernel, *op),
    }
    let _ = writeln!(out, ".visible .entry {entry}({params})");
    out.push_str(&body);
    Ok(())
}

fn emit_gid_preamble(out: &mut String) {
    out.push_str("    mov.u32 %block, %ctaid.x;\n");
    out.push_str("    mov.u32 %width, %ntid.x;\n");
    out.push_str("    mov.u32 %thread, %tid.x;\n");
    out.push_str("    mad.lo.u32 %gid, %block, %width, %thread;\n");
    out.push_str("    ld.param.u32 %n, [n];\n");
    out.push_str("    setp.ge.u32 %p, %gid, %n;\n");
    out.push_str("    @%p bra DONE;\n");
}

fn emit_affine_i64_ptx(out: &mut String, kernel: &GpuKernelSpec, scale: i64, bias: i64) {
    let _ = writeln!(out, ".reqntid {}, 1, 1\n{{", kernel.local_size_x);
    out.push_str("    .reg .u32 %block, %width, %thread, %gid, %n;\n");
    out.push_str("    .reg .s64 %val, %hi, %sign, %res, %product;\n");
    out.push_str("    .reg .u64 %in, %out, %off;\n");
    out.push_str("    .reg .pred %p, %ovf;\n");
    emit_gid_preamble(out);
    out.push_str("    ld.param.u64 %in, [in_ptr];\n");
    out.push_str("    ld.param.u64 %out, [out_ptr];\n");
    out.push_str("    mul.wide.u32 %off, %gid, 8;\n");
    out.push_str("    add.u64 %in, %in, %off;\n");
    out.push_str("    add.u64 %out, %out, %off;\n");
    out.push_str("    ld.global.s64 %val, [%in];\n");
    // G1: trap on signed 64-bit multiply overflow instead of silent wraparound.
    let _ = writeln!(out, "    mul.lo.s64 %res, %val, {scale};");
    let _ = writeln!(out, "    mul.hi.s64 %hi, %val, {scale};");
    out.push_str("    shr.s64 %sign, %res, 63;\n");
    out.push_str("    setp.ne.s64 %ovf, %hi, %sign;\n");
    out.push_str("    @%ovf trap;\n");
    out.push_str("    mov.s64 %product, %res;\n");
    let _ = writeln!(out, "    add.s64 %res, %res, {bias};");
    if bias != 0 {
        let comparison = if bias > 0 { "lt" } else { "gt" };
        let _ = writeln!(out, "    setp.{comparison}.s64 %ovf, %res, %product;");
        out.push_str("    @%ovf trap;\n");
    }
    out.push_str("    st.global.s64 [%out], %res;\n");
    out.push_str("DONE:\n    ret;\n}\n");
}

fn emit_saxpy_f32_ptx(out: &mut String, kernel: &GpuKernelSpec) {
    let _ = writeln!(out, ".reqntid {}, 1, 1\n{{", kernel.local_size_x);
    out.push_str("    .reg .u32 %block, %width, %thread, %gid, %n;\n");
    out.push_str("    .reg .f32 %a, %xv, %yv, %res;\n");
    out.push_str("    .reg .u64 %xp, %yp, %off;\n");
    out.push_str("    .reg .pred %p;\n");
    emit_gid_preamble(out);
    out.push_str("    ld.param.f32 %a, [a];\n");
    out.push_str("    ld.param.u64 %xp, [x_ptr];\n");
    out.push_str("    ld.param.u64 %yp, [y_ptr];\n");
    out.push_str("    mul.wide.u32 %off, %gid, 4;\n");
    out.push_str("    add.u64 %xp, %xp, %off;\n");
    out.push_str("    add.u64 %yp, %yp, %off;\n");
    out.push_str("    ld.global.f32 %xv, [%xp];\n");
    out.push_str("    ld.global.f32 %yv, [%yp];\n");
    out.push_str("    mul.f32 %res, %a, %xv;\n");
    out.push_str("    add.f32 %res, %res, %yv;\n");
    out.push_str("    st.global.f32 [%yp], %res;\n");
    out.push_str("DONE:\n    ret;\n}\n");
}

fn emit_bin_f32_ptx(out: &mut String, kernel: &GpuKernelSpec, op: GpuBinOp) {
    let _ = writeln!(out, ".reqntid {}, 1, 1\n{{", kernel.local_size_x);
    out.push_str("    .reg .u32 %block, %width, %thread, %gid, %n;\n");
    out.push_str("    .reg .f32 %xv, %yv, %res;\n");
    out.push_str("    .reg .u64 %xp, %yp, %off;\n");
    out.push_str("    .reg .pred %p;\n");
    emit_gid_preamble(out);
    out.push_str("    ld.param.u64 %xp, [x_ptr];\n");
    out.push_str("    ld.param.u64 %yp, [y_ptr];\n");
    out.push_str("    mul.wide.u32 %off, %gid, 4;\n");
    out.push_str("    add.u64 %xp, %xp, %off;\n");
    out.push_str("    add.u64 %yp, %yp, %off;\n");
    out.push_str("    ld.global.f32 %xv, [%xp];\n");
    out.push_str("    ld.global.f32 %yv, [%yp];\n");
    let instr = match op {
        GpuBinOp::Add => "add.f32",
        GpuBinOp::Sub => "sub.f32",
        GpuBinOp::Mul => "mul.f32",
    };
    let _ = writeln!(out, "    {instr} %res, %yv, %xv;");
    out.push_str("    st.global.f32 [%yp], %res;\n");
    out.push_str("DONE:\n    ret;\n}\n");
}
