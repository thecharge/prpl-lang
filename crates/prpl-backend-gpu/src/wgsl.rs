//! WebGPU Shading Language (WGSL) compute shader emitter for verified `@gpu fn` kernels.

use crate::{GpuBinOp, GpuKernelKind, GpuKernelSpec};

/// Emit a portable WebGPU WGSL `@compute` shader for `spec`.
pub fn emit_wgsl(spec: &GpuKernelSpec) -> Result<String, String> {
    spec.validate()?;
    let wg = spec.local_size_x;
    if wg > 256 {
        return Err(prpl_diag::error_text!(wgsl_workgroup_limit).to_owned());
    }
    let name = spec.safe_entry_name();
    let body = match &spec.kind {
        GpuKernelKind::AffineI64 { .. } => {
            // G6: WGSL forbids 64-bit integer storage buffers by specification.
            return Err(prpl_diag::error_text!(wgsl_64bit_storage).to_owned());
        }
        GpuKernelKind::SaxpyF32 => format!(
            "struct Uniforms {{ a: f32 }}\n\
             @group(0) @binding(0) var<uniform> u: Uniforms;\n\
             @group(0) @binding(1) var<storage, read> x: array<f32>;\n\
             @group(0) @binding(2) var<storage, read_write> y: array<f32>;\n\n\
             @compute @workgroup_size({wg})\n\
             fn {name}(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) num_wg: vec3<u32>) {{\n\
                 let i = gid.x + gid.y * (num_wg.x * {wg}u);\n\
                 if (i < min(arrayLength(&x), arrayLength(&y))) {{\n\
                     // G5: separate product statement to discourage unintended FMA fusion vs CPU.\n\
                     let prod = u.a * x[i];\n\
                     y[i] = prod + y[i];\n\
                 }}\n\
             }}\n"
        ),
        GpuKernelKind::BinaryArrayF32 { op } => {
            let sym = match op {
                GpuBinOp::Add => "+",
                GpuBinOp::Sub => "-",
                GpuBinOp::Mul => "*",
            };
            format!(
                "@group(0) @binding(0) var<storage, read> x: array<f32>;\n\
                 @group(0) @binding(1) var<storage, read_write> y: array<f32>;\n\n\
                 @compute @workgroup_size({wg})\n\
                 fn {name}(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) num_wg: vec3<u32>) {{\n\
                     let i = gid.x + gid.y * (num_wg.x * {wg}u);\n\
                     if (i < min(arrayLength(&x), arrayLength(&y))) {{\n\
                         y[i] = y[i] {sym} x[i];\n\
                     }}\n\
                 }}\n"
            )
        }
    };
    Ok(body)
}
