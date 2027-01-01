//! WebGPU Shading Language (WGSL) compute shader emitter for verified `@gpu fn` kernels.

use crate::{GpuBinOp, GpuKernelKind, GpuKernelSpec};

fn math_operation(op: prpl_stdlib_meta::math::WebMath) -> &'static str {
    use prpl_stdlib_meta::math::WebMath;
    match op {
        WebMath::Absolute => "a & 0x7fffffffu",
        WebMath::CopySign => "(a & 0x7fffffffu) | (b & 0x80000000u)",
        WebMath::Ceiling => "prpl_round(a, 1u)",
        WebMath::Floor => "prpl_round(a, 2u)",
        WebMath::Truncate => "prpl_round(a, 0u)",
        WebMath::RoundEven => "prpl_round(a, 3u)",
        WebMath::SquareRoot => "prpl_root(a)",
        WebMath::NextAfter => "prpl_next(a, b)",
    }
}

/// Emit a portable WebGPU WGSL `@compute` shader for `spec`.
pub fn emit_wgsl(spec: &GpuKernelSpec) -> Result<String, String> {
    spec.validate()?;
    let wg = spec.local_size_x;
    if wg > 256 {
        return Err(prpl_diag::error_text!(wgsl_workgroup_limit).to_owned());
    }
    let name = spec.safe_entry_name();
    let body = match &spec.kind {
        GpuKernelKind::WebMath(op) => include_str!("web_math.wgsl")
            .replace("PRPL_OPERATION", math_operation(*op))
            .replace("PRPL_WIDTH", &wg.to_string())
            .replace("PRPL_ENTRY", &name),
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
        GpuKernelKind::ReduceSumF32 => emit_wgsl_reduce_sum_f32(wg, &name)?,
        GpuKernelKind::WarpReduceSumF32 => {
            return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
        }
    };
    Ok(body)
}

fn emit_wgsl_reduce_sum_f32(wg: u32, name: &str) -> Result<String, String> {
    if !wg.is_power_of_two() {
        return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
    }
    let half = wg >> 1;
    Ok(format!(
        "@group(0) @binding(0) var<storage, read> x: array<f32>;\n\
         @group(0) @binding(1) var<storage, read_write> y: array<f32>;\n\
         var<workgroup> smem: array<f32, {wg}>;\n\n\
         @compute @workgroup_size({wg})\n\
         fn {name}(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>) {{\n\
             let tid = lid.x;\n\
             var acc: f32 = 0.0;\n\
             if (gid.x < arrayLength(&x)) {{\n\
                 acc = x[gid.x];\n\
             }}\n\
             smem[tid] = acc;\n\
             workgroupBarrier();\n\
             var stride: u32 = {half}u;\n\
             loop {{\n\
                 if (stride == 0u) {{\n\
                     break;\n\
                 }}\n\
                 if (tid < stride) {{\n\
                     smem[tid] = smem[tid] + smem[tid + stride];\n\
                 }}\n\
                 workgroupBarrier();\n\
                 stride = stride >> 1u;\n\
             }}\n\
             if (tid == 0u && wid.x < arrayLength(&y)) {{\n\
                 y[wid.x] = smem[0];\n\
             }}\n\
         }}\n"
    ))
}
