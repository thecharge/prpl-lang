//! WebGPU Shading Language (WGSL) compute shader emitter for verified `@gpu fn` kernels.

use crate::{GpuBinOp, GpuKernelKind, GpuKernelSpec};

/// Emit a portable WebGPU WGSL `@compute` shader for `spec`.
pub fn emit_wgsl(spec: &GpuKernelSpec) -> Result<String, String> {
    let wg = spec.local_size_x.max(1);
    let name = &spec.name;
    let body = match &spec.kind {
        GpuKernelKind::AffineI64 { scale, bias } => format!(
            "@group(0) @binding(0) var<storage, read> src: array<i32>;\n\
             @group(0) @binding(1) var<storage, read_write> dst: array<i32>;\n\n\
             @compute @workgroup_size({wg})\n\
             fn {name}(@builtin(global_invocation_id) gid: vec3<u32>) {{\n\
                 let i = gid.x;\n\
                 if (i < arrayLength(&dst)) {{\n\
                     dst[i] = src[i] * {scale} + {bias};\n\
                 }}\n\
             }}\n"
        ),
        GpuKernelKind::SaxpyF32 => format!(
            "struct Uniforms {{ a: f32 }}\n\
             @group(0) @binding(0) var<uniform> u: Uniforms;\n\
             @group(0) @binding(1) var<storage, read> x: array<f32>;\n\
             @group(0) @binding(2) var<storage, read_write> y: array<f32>;\n\n\
             @compute @workgroup_size({wg})\n\
             fn {name}(@builtin(global_invocation_id) gid: vec3<u32>) {{\n\
                 let i = gid.x;\n\
                 if (i < arrayLength(&y)) {{\n\
                     y[i] = u.a * x[i] + y[i];\n\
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
                 fn {name}(@builtin(global_invocation_id) gid: vec3<u32>) {{\n\
                     let i = gid.x;\n\
                     if (i < arrayLength(&y)) {{\n\
                         y[i] = y[i] {sym} x[i];\n\
                     }}\n\
                 }}\n"
            )
        }
    };
    Ok(body)
}
