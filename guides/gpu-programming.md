# Production GPU Programming Guide

PRPL lets you write data-parallel `@gpu` compute kernels once in typed PRPL code.
Compile the same kernel to WebGPU WGSL, Vulkan SPIR-V, NVIDIA CUDA PTX, or AMD ROCm HIP.

## Supported GPU backends

| Backend | CLI flag | Output artifact | Typical hardware |
| :--- | :--- | :--- | :--- |
| WebGPU | `--backend gpu --gpu-format wgsl` | `.wgsl` shader | Browsers, Dawn, wgpu |
| Vulkan | `--backend gpu --gpu-format spirv` | `.spv` binary | Linux/Windows/Android GPUs |
| NVIDIA CUDA | `--backend gpu --gpu-format ptx` | `.ptx` assembly (`sm_89`/`sm_90`) | NVIDIA RTX / Hopper / Ada |
| AMD ROCm | `--backend gpu --gpu-format rocm` | AMDGPU code object (`gfx942`) | AMD Instinct / Radeon |

Declare Level 3 and GPU capability in `pkg.toml` before building kernels:

```toml
[package]
name = "gpu_compute"
version = "0.1.0"
level = 3

[capabilities]
gpu = true
```

See [Chapter 13: GPU Compute Kernels](../language/13-gpu-kernels.md) and [`std/gpu`](../std/gpu.md) for quick reference.

## Kernel rules and restrictions

GPU hardware executes thousands of lanes in lockstep with no dynamic heap allocator.
Follow four strict rules inside every `@gpu` function:

1. **Pure numeric math only:** Use `int`, `float`, numeric slices, and supported binary32 `std/math` functions.
2. **No heap allocation or I/O:** Do not allocate strings, maps, or call filesystem or network APIs inside `@gpu`.
3. **Explicit mutation audits:** Annotate every `@gpu` kernel that writes to an output buffer with `@allow_mutation(...)`.
4. **Indexed lane access:** Accept the lane index `i: int` as the first parameter and stay within dispatched bounds.

## Writing and running a portable kernel

Execute `@gpu` kernels directly through `gpu.run(kernel, count, ...)` in tests and host tools.
The runtime checks lane bounds and executes identical math on host VM or compiled GPU backends.

```prpl
use `std/gpu`

@gpu
@allow_mutation(`write SAXPY output lane in place`)
fn saxpy(i: int, alpha: float, x: float[], mut y: float[]) {
    y[i] = alpha * x[i] + y[i]
}

@gpu
@allow_mutation(`clamp scaled pixel luminance to 255.0`)
fn brighten(i: int, gain: float, src: float[], mut dst: float[]) {
    let v = src[i] * gain
    if v > 255.0 {
        dst[i] = 255.0
    } else {
        dst[i] = v
    }
}

@unit
test `GPU kernels match host reference math` {
    let x = [1.0, 2.0, 3.0, 4.0]
    let y0 = [10.0, 20.0, 30.0, 40.0]
    @allow_mutation(`host staging buffer for SAXPY`)
    let mut y = [10.0, 20.0, 30.0, 40.0]

    gpu.run(saxpy, 4, 2.5, x, y)
    for i in 0..4 {
        assert(y[i] == 2.5 * x[i] + y0[i], `SAXPY lane matches reference`)
    }

    let pixels = [50.0, 120.0, 200.0, 255.0]
    @allow_mutation(`host staging buffer for brighten`)
    let mut out = [0.0, 0.0, 0.0, 0.0]
    gpu.run(brighten, 4, 1.5, pixels, out)
    assert(out == [75.0, 180.0, 255.0, 255.0], `brighten saturates at 255.0`)
    print(`saxpy={y} bright={out}`)
}
```

## Emitting shaders for all four targets

Compile the same source file into each GPU backend artifact:

```bash
prpl build --level 3 --backend gpu --gpu-format wgsl kernel.prpl -o kernel.wgsl
prpl build --level 3 --backend gpu --gpu-format spirv kernel.prpl -o kernel.spv
prpl build --level 3 --backend gpu --gpu-format ptx kernel.prpl -o kernel.ptx
prpl build --level 3 --backend gpu --gpu-format rocm kernel.prpl -o kernel.hsaco
```

Inspect the generated `.wgsl` or `.ptx` text directly to audit register pressure and loop structure.

## Buffers, staging, and host readback

Keep host-to-device transfers batched to avoid PCIe or browser staging bottlenecks:

1. **Pack dense arrays:** Store numeric buffers as flat `float[]` or `int[]` slices (Struct-of-Arrays layout).
2. **Reuse staging buffers:** Avoid reallocating input and output slices inside frame loops.
3. **Batch dispatches:** Combine adjacent elementwise stages into one fused `@gpu` kernel whenever possible.
4. **Minimize readback:** Copy results back to the CPU only at synchronization boundaries or frame checkpoints.

## Shared memory, barriers, and reductions

On CUDA PTX, ROCm HIP, SPIR-V, and WGSL, workgroups cooperate via fast on-chip shared memory:

- **Tile size:** Choose workgroup sizes that are multiples of 32 (CUDA warp) or 64 (AMD wavefront).
- **Barrier sync:** Synchronize all lanes in a workgroup before reading shared tiles written by neighbor lanes.
- **Subgroup shuffles:** Use warp/wavefront reductions for dot products and histograms before writing one partial sum per group.
- **Bank conflicts:** Pad 2D shared tiles by 1 element when transposing matrices.

## Binary32 math and numerical parity testing

GPUs run 32-bit floats (`binary32`) fastest.
PRPL's [`std/math`](../std/math.md) provides explicit `_f32` variants (`sqrt_f32`, `fma_f32`, `sin_f32`, `cos_f32`, `exp_f32`, `log_f32`).
Use them so CPU tests match exact 32-bit GPU rounding.

Always write a parity test that compares GPU output against a host reference within a strict ULP or absolute tolerance:

```prpl
use `std/math`

fn within_eps(a: float, b: float, eps: float): bool {
    return math.abs(a - b) <= eps
}
```

Run tests on both the VM and native builds before deploying to device hardware:

```bash
prpl check --level 3 kernel.prpl
prpl test --vm --level 3 kernel.prpl
prpl test --level 3 kernel.prpl
```

## Profiling and troubleshooting

Profile host dispatch overhead and memory traffic with `prpl profile`:

```bash
prpl profile --native --slots kernel.prpl
```

Common driver and compiler issues:

- **`E030: @gpu requires PRPL Level 3`:** Set `level = 3` in `pkg.toml` or pass `--level 3`.
- **Missing `@allow_mutation`:** Add `@allow_mutation(\`reason\`)` on kernels and mutable staging buffers.
- **Vulkan / CUDA loader not found:** Check `vulkaninfo --summary`, `nvidia-smi`, or `rocminfo` on your host PATH.
- **Precision drift between CPU and GPU:** Switch host reference assertions to `std/math` `_f32` functions and check `within_eps`.
