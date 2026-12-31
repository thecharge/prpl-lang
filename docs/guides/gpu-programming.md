# Production GPU Programming Guide

PRPL lets you write data-parallel `@gpu` compute kernels once in typed PRPL code.
Compile the same kernel to WebGPU WGSL, Vulkan SPIR-V, NVIDIA CUDA PTX, or AMD ROCm HIP.

## Supported GPU backends

| Backend | CLI flag | Output artifact | Typical hardware |
| :--- | :--- | :--- | :--- |
| WebGPU | `--backend gpu --gpu-format wgsl` | `.wgsl` shader | Browsers, Dawn, wgpu |
| Vulkan | `--backend gpu --gpu-format spirv` | `.spv` binary | Linux, Windows, Android GPUs |
| NVIDIA CUDA | `--backend gpu --gpu-format ptx` | `.ptx` assembly (`sm_52`–`sm_90`) | NVIDIA RTX, Ada, Hopper |
| AMD ROCm | `--backend gpu --gpu-format hip` | `.hip` / AMDGPU code object | AMD Instinct, Radeon |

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

## Portable `KernelPlan`, dtype matrix, and 2D grid bounds

PRPL validates every kernel launch through a portable `KernelPlan` before emitting shaders or dispatching workgroups.
Unsupported scalar types fail closed at compile time with zero silent narrowing.

| Profile | Supported dtypes | Max workgroup X | Max groups per axis |
| :--- | :--- | :---: | :---: |
| `WgslWebGpu` | `u32`, `i32`, `f32` | 256 | 65,535 |
| `SpirvVulkan13` | `u32`, `i32`, `f32`, `i64` | 1,024 | 65,535 |
| `PtxCuda` | `i8`, `u32`, `i32`, `f32`, `i64`, `f64` | 1,024 | 65,535 |
| `HipRocm` | `i8`, `u32`, `i32`, `f32`, `i64`, `f64` | 1,024 | 65,535 |

Requesting `i64` or `f64` on `WgslWebGpu` returns an explicit unsupported-dtype error instead of truncating to 32 bits.
Host dispatch computes `DispatchGrid2D` dimensions in widened 64-bit arithmetic and issues a `LaneCertificate`.
This certificate proves `groups_x * local_size_x * groups_y` cannot wrap a 32-bit flattened lane index.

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
prpl build --level 3 --backend gpu --gpu-format hip kernel.prpl -o kernel.hip
```

Inspect the generated `.wgsl`, `.ptx`, or `.hip` text directly to audit register pressure and loop structure.

## Buffers, staging, shared memory, and reductions

Keep host-to-device transfers batched to avoid PCIe or browser staging bottlenecks:

1. **Pack dense arrays:** Store numeric buffers as flat `float[]` or `int[]` slices (Struct-of-Arrays layout).
2. **Reuse staging buffers:** Avoid reallocating input and output slices inside frame loops.
3. **Batch dispatches:** Combine adjacent elementwise stages into one fused `@gpu` kernel whenever possible.
4. **Minimize readback:** Copy results back to the CPU only at synchronization boundaries or frame checkpoints.

On CUDA PTX, ROCm HIP, SPIR-V, and WGSL, workgroups cooperate via fast on-chip shared memory (`.shared`):

- **Tile size:** Choose workgroup sizes that are multiples of 32 (CUDA warp) or 64 (AMD wavefront).
- **Barrier sync (`bar.sync`):** Synchronize all lanes in a workgroup before reading shared tiles written by neighbor lanes.
- **Subgroup shuffles:** Use warp or wavefront reductions for dot products before writing one partial sum per group.
- **Bank conflicts:** Pad 2D shared tiles by 1 element when transposing matrices.

## Binary32 math and host/device parity testing

GPUs run 32-bit floats (`binary32`) fastest.
PRPL's [`std/math`](../std/math.md) provides explicit `_f32` variants (`sqrt_f32`, `fma_f32`, `sin_f32`, `cos_f32`, `exp_f32`, `log_f32`).
Use them so CPU tests match exact 32-bit GPU rounding.

```prpl
use `std/math`

fn within_eps(a: float, b: float, eps: float): bool {
    return math.abs(a - b) <= eps
}
```

PRPL verifies host/device parity across four software and cross-platform harnesses with zero paid GPU runners:

- **Linux Vulkan Lavapipe and `spirv-val`:** Runs bit-exact `N=0,1,63,64,65,127,129` boundary parity against the VM.
  ```bash
  VK_ICD_FILENAMES=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -n1) \
    python3 tests/hooks/test_vulkan_dispatch.py target/release/prpl
  ```
- **WebGPU WGSL (`naga` + Chromium Dawn/SwiftShader):** Validates emitted WGSL and verifies headless browser readbacks.
  ```bash
  python3 tests/hooks/test_webgpu_dispatch.py target/release/prpl
  ```
- **Windows DX12 WARP:** Executes emitted WGSL via `wgpu` DX12 software fallback with CPU parity assertions.
  ```powershell
  cargo test --locked -p prpl-backend-gpu --features warp-test
  ```
- **macOS MSL compile check:** Cross-compiles WGSL to `.metal` via `naga` and verifies with `xcrun -sdk macosx metal -c`.

## Tier-3 real-hardware smoke setup

Run opt-in real-hardware smoke tests on local NVIDIA CUDA, AMD ROCm, Apple Silicon Metal, or Modal T4:

```bash
python3 scripts/verify_gpu_hardware.py --dry-run
python3 scripts/verify_gpu_hardware.py --provider cuda
python3 scripts/verify_gpu_hardware.py --provider rocm
python3 scripts/verify_gpu_hardware.py --provider metal
python3 scripts/verify_gpu_hardware.py --provider modal
```

The runner fails closed when the requested driver or token is absent.
Passing runs write a verified receipt to `benchmarks/gpu_compute/hardware_receipt.json`.

## Profiling and troubleshooting

Profile host dispatch overhead and memory traffic with `prpl profile`:

```bash
prpl profile --native --slots kernel.prpl
```

Common driver and compiler issues:

- **`E030: @gpu requires PRPL Level 3`:** Set `level = 3` in `pkg.toml` or pass `--level 3`.
- **Missing `@allow_mutation`:** Add `@allow_mutation(\`reason\`)` on kernels and mutable staging buffers.
- **Unsupported WGSL dtype:** Switch 64-bit `i64`/`f64` buffers to `i32`/`f32`, or target `spirv`, `ptx`, or `hip`.
- **Vulkan or CUDA loader missing:** Check `vulkaninfo --summary`, `nvidia-smi`, or `rocminfo` on your host `PATH`.
- **Precision drift between CPU and GPU:** Switch host assertions to `std/math` `_f32` functions and check `within_eps`.
