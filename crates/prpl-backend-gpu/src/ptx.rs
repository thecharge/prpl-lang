//! PTX 8.0 compute kernel emitter targeting NVIDIA `sm_80` (`Task 15.8`, `S-L3-5`).

use crate::{GpuBinOp, GpuKernelKind, GpuKernelSpec};
use std::fmt::Write as _;

/// Emit a standalone PTX 7.0 module targeting `sm_52+` (JITs forward to all modern NVIDIA GPUs).
pub fn emit_ptx(kernel: &GpuKernelSpec) -> Result<String, String> {
    let mut out = String::from(".version 7.0\n.target sm_52\n.address_size 64\n\n");
    emit_ptx_entry(&mut out, kernel)?;
    Ok(out)
}

/// Emit a single PTX `.visible .entry` kernel definition without a module header.
pub fn emit_ptx_entry(out: &mut String, kernel: &GpuKernelSpec) -> Result<(), String> {
    kernel.validate()?;
    match &kernel.kind {
        GpuKernelKind::AffineI64 { scale, bias } => {
            emit_affine_i64_ptx(out, kernel, *scale, *bias);
        }
        GpuKernelKind::SaxpyF32 => emit_saxpy_f32_ptx(out, kernel),
        GpuKernelKind::BinaryArrayF32 { op } => emit_bin_f32_ptx(out, kernel, *op),
    }
    Ok(())
}

fn emit_gid_preamble(out: &mut String) {
    out.push_str("    mov.u32 %ctaid, %ctaid.x;\n");
    out.push_str("    mov.u32 %ntid, %ntid.x;\n");
    out.push_str("    mov.u32 %tid, %tid.x;\n");
    out.push_str("    mad.lo.u32 %gid, %ctaid, %ntid, %tid;\n");
    out.push_str("    ld.param.u32 %n, [n];\n");
    out.push_str("    setp.ge.u32 %p, %gid, %n;\n");
    out.push_str("    @%p bra DONE;\n");
}

fn emit_affine_i64_ptx(out: &mut String, kernel: &GpuKernelSpec, scale: i64, bias: i64) {
    let entry = kernel.safe_entry_name();
    let _ = writeln!(
        out,
        ".visible .entry {entry}(.param .u64 in_ptr, .param .u64 out_ptr, .param .u32 n)"
    );
    let _ = writeln!(out, ".reqntid {}, 1, 1\n{{", kernel.local_size_x);
    out.push_str("    .reg .u32 %ctaid, %ntid, %tid, %gid, %n;\n");
    out.push_str("    .reg .s64 %val, %hi, %sign, %res;\n");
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
    let _ = writeln!(out, "    add.s64 %res, %res, {bias};");
    out.push_str("    st.global.s64 [%out], %res;\n");
    out.push_str("DONE:\n    ret;\n}\n");
}

fn emit_saxpy_f32_ptx(out: &mut String, kernel: &GpuKernelSpec) {
    let _ = writeln!(
        out,
        ".visible .entry {}(.param .u32 n, .param .f32 a, .param .u64 x_ptr, .param .u64 y_ptr)",
        kernel.name
    );
    let _ = writeln!(out, ".reqntid {}, 1, 1\n{{", kernel.local_size_x);
    out.push_str("    .reg .u32 %ctaid, %ntid, %tid, %gid, %n;\n");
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
    let _ = writeln!(
        out,
        ".visible .entry {}(.param .u32 n, .param .u64 x_ptr, .param .u64 y_ptr)",
        kernel.name
    );
    let _ = writeln!(out, ".reqntid {}, 1, 1\n{{", kernel.local_size_x);
    out.push_str("    .reg .u32 %ctaid, %ntid, %tid, %gid, %n;\n");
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
