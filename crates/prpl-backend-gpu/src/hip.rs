//! Freestanding HIP device code for AMD targets. No device library calls are required.
use crate::{GpuBinOp, GpuKernelKind, GpuKernelSpec, Parameter};

/// Prefix every symbol so C++ keywords remain valid PRPL kernel names.
pub fn hip_entry(kernel: &GpuKernelSpec) -> String {
    format!("prpl_{}", kernel.safe_entry_name())
}

/// Emit one 1D HIP kernel with a fixed workgroup width and a checked tail.
pub fn emit_hip(kernel: &GpuKernelSpec) -> Result<String, String> {
    kernel.validate()?;
    if kernel.local_size_x > 1024 {
        return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
    }
    let entry = hip_entry(kernel);
    let params = kernel.kind.declaration(Parameter::hip);
    let width = kernel.local_size_x;
    let operation = match kernel.kind {
        GpuKernelKind::WebMath(_) => return Err(prpl_diag::error_text!(gpu_math_wgsl).to_owned()),
        GpuKernelKind::SaxpyF32 => "y[i] = a * x[i] + y[i];".to_owned(),
        GpuKernelKind::BinaryArrayF32 { op } => {
            let symbol = match op {
                GpuBinOp::Add => '+',
                GpuBinOp::Sub => '-',
                GpuBinOp::Mul => '*',
            };
            format!("y[i] = y[i] {symbol} x[i];")
        }
        GpuKernelKind::AffineI64 { scale, bias } => affine(scale, bias),
    };
    Ok(format!(
        r#"#pragma clang fp contract(off)
extern "C" __attribute__((global)) __attribute__((amdgpu_flat_work_group_size({width}, {width})))
void {entry}({params}) {{
    const unsigned long long i = __builtin_amdgcn_workgroup_id_x() * {width}ull
                               + __builtin_amdgcn_workitem_id_x();
    if (i >= n) return;
    {operation}
}}
"#
    ))
}

fn affine(scale: i64, bias: i64) -> String {
    fn literal(n: i64) -> String {
        if n == i64::MIN {
            "(-9223372036854775807LL - 1LL)".to_owned()
        } else {
            format!("{n}LL")
        }
    }
    format!(
        "long long product, result;\n    if (__builtin_mul_overflow(x[i], {}, &product) ||\n        __builtin_add_overflow(product, {}, &result)) __builtin_trap();\n    y[i] = result;",
        literal(scale),
        literal(bias)
    )
}
