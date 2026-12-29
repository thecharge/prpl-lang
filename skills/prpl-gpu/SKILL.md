---
name: prpl-gpu
description: Author and compile portable PRPL @gpu kernels for WGSL, SPIR-V, CUDA PTX, and ROCm HIP.
---

# PRPL GPU Backends

PRPL compiles `@gpu` kernels once to WebGPU WGSL, Vulkan SPIR-V, NVIDIA CUDA PTX (`sm_52`, `sm_80`), and AMD ROCm HIP.
Declare `gpu = true` under `[capabilities]` in `pkg.toml` (Level 3).

## GPU Target Flags

- `prpl build --backend gpu --gpu-format wgsl kernel.prpl -o k.wgsl` (WebGPU).
- `--gpu-format spirv` (Vulkan), `--gpu-format ptx` (CUDA `sm_52`/`sm_80`), `--gpu-format hip` (ROCm).

```prpl
use `std/gpu`

@gpu
@allow_mutation(`in-place SAXPY output buffer update on GPU`)
fn saxpy(i: int, a: float, x: float[], mut y: float[]) {
    y[i] = a * x[i] + y[i]
}

let x = [1.0, 2.0, 3.0, 4.0]
@allow_mutation(`host staging output vector`)
let mut y = [10.0, 20.0, 30.0, 40.0]
gpu.run(saxpy, 4, 2.0, x, y)
assert(y == [12.0, 24.0, 36.0, 48.0], `gpu saxpy parity`)
```

## Rules

- ALWAYS guard workgroup and tail thread indices against output buffer length.
- NEVER allocate dynamically inside `@gpu` kernels or add `gpu = true` without approval.
