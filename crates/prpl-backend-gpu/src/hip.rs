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
        GpuKernelKind::ReduceSumF32 => return emit_reduce_hip(&entry, &params, width),
        GpuKernelKind::WarpReduceSumF32 => return emit_warp_reduce_hip(&entry, &params, width),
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

fn emit_reduce_hip(entry: &str, params: &str, width: u32) -> Result<String, String> {
    if !width.is_power_of_two() {
        return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
    }
    let half = width >> 1;
    Ok(format!(
        r#"#pragma clang fp contract(off)
#ifndef __shared__
#define __shared__ __attribute__((shared))
#endif
static __attribute__((device)) inline void __syncthreads(void) {{
    __builtin_amdgcn_s_barrier();
}}
extern "C" __attribute__((global)) __attribute__((amdgpu_flat_work_group_size({width}, {width})))
void {entry}({params}) {{
    __shared__ float smem[{width}];
    const unsigned tid = __builtin_amdgcn_workitem_id_x();
    const unsigned bid = __builtin_amdgcn_workgroup_id_x();
    const unsigned long long i = (unsigned long long)bid * {width}ull + tid;
    smem[tid] = (i < n) ? x[i] : 0.0f;
    __syncthreads();
    for (unsigned stride = {half}u; stride > 0u; stride >>= 1) {{
        if (tid < stride) {{
            smem[tid] = smem[tid] + smem[tid + stride];
        }}
        __syncthreads();
    }}
    if (tid == 0u) {{
        y[bid] = smem[0];
    }}
}}
"#
    ))
}

fn emit_warp_reduce_hip(entry: &str, params: &str, width: u32) -> Result<String, String> {
    if width < 32 || !width.is_power_of_two() {
        return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
    }
    Ok(format!(
        r#"#pragma clang fp contract(off)
#ifndef __shared__
#define __shared__ __attribute__((shared))
#endif
static __attribute__((device)) inline void __syncthreads(void) {{
    __builtin_amdgcn_s_barrier();
}}
static __attribute__((device)) inline float __shfl_xor(float v, unsigned mask) {{
    const unsigned lane = __builtin_amdgcn_workitem_id_x() & (__AMDGCN_WAVEFRONT_SIZE - 1u);
    int bits;
    __builtin_memcpy(&bits, &v, sizeof(bits));
    int peer = __builtin_amdgcn_ds_bpermute((int)((lane ^ mask) << 2), bits);
    float out;
    __builtin_memcpy(&out, &peer, sizeof(out));
    return out;
}}
extern "C" __attribute__((global)) __attribute__((amdgpu_flat_work_group_size({width}, {width})))
void {entry}({params}) {{
    __shared__ float wsum[32];
    const unsigned tid = __builtin_amdgcn_workitem_id_x();
    const unsigned bid = __builtin_amdgcn_workgroup_id_x();
    const unsigned long long i = (unsigned long long)bid * {width}ull + tid;
    float val = (i < n) ? x[i] : 0.0f;
    for (unsigned offset = __AMDGCN_WAVEFRONT_SIZE >> 1; offset > 0u; offset >>= 1) {{
        val = val + __shfl_xor(val, offset);
    }}
    const unsigned lane = tid & (__AMDGCN_WAVEFRONT_SIZE - 1u);
    const unsigned wave = tid / __AMDGCN_WAVEFRONT_SIZE;
    const unsigned waves = ({width}u + __AMDGCN_WAVEFRONT_SIZE - 1u) / __AMDGCN_WAVEFRONT_SIZE;
    if (lane == 0u) {{
        wsum[wave] = val;
    }}
    __syncthreads();
    if (tid == 0u) {{
        float total = 0.0f;
        for (unsigned w = 0u; w < waves; ++w) {{
            total = total + wsum[w];
        }}
        y[bid] = total;
    }}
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
