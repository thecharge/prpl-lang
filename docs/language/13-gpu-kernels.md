# Chapter 13: GPU Compute Kernels (CUDA, ROCm, SPIR-V, WGSL)
Write portable compute kernels once with `@gpu`. Target NVIDIA CUDA PTX, AMD ROCm HIP, Vulkan SPIR-V, or WebGPU WGSL.

## GPU Targets

| Backend | Flag | Output |
| :--- | :--- | :--- |
| Vulkan | `--backend gpu --gpu-format spirv` | Binary `.spv` compute shader |
| NVIDIA CUDA | `--backend gpu --gpu-format ptx` | Portable PTX assembly |
| AMD ROCm | `--backend gpu --gpu-format rocm` | AMDGPU code object |
| WebGPU | `--backend gpu --gpu-format wgsl` | Browser and native WGSL |

## Step-by-Step: Run a SAXPY Kernel
1. Mark a typed function with `@gpu` and an explicit `@allow_mutation` reason.
2. Call `gpu.run(kernel, count, ...)` to execute the same math on host or GPU.
3. Compile the same file to SPIR-V, PTX, ROCm, or WGSL without rewriting code.

```prpl
use `std/gpu`

@gpu
@allow_mutation(`in-place SAXPY output buffer update on GPU`)
fn book_saxpy(i: int, a: float, x: float[], mut y: float[]) {
    y[i] = a * x[i] + y[i]
}

test `GPU SAXPY Compute Kernel` {
    let x = [1.0, 2.0, 3.0, 4.0]
    @allow_mutation(`host staging output vector for GPU SAXPY`)
    let mut y = [10.0, 20.0, 30.0, 40.0]
    gpu.run(book_saxpy, 4, 2.0, x, y)
    assert(y[0] == 12.0 && y[3] == 48.0, `SAXPY updates every lane`)
    print(`gpu_saxpy={y}`)
}
```

Output:

```text
gpu_saxpy=[12.0, 24.0, 36.0, 48.0]
```

Verified test: `GPU SAXPY Compute Kernel` (`39d37bfdb2a8`).
