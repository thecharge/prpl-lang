# Chapter 13: GPU Compute Kernels (CUDA, ROCm, SPIR-V, WGSL)
Write portable compute kernels once with `@gpu`.
Target NVIDIA CUDA PTX, AMD ROCm HIP, Vulkan SPIR-V, or WebGPU WGSL.
## GPU Targets
| Backend | Flag | Output |
| :--- | :--- | :--- |
| Vulkan | `--backend gpu --gpu-format spirv` | Binary `.spv` compute shader |
| NVIDIA CUDA | `--backend gpu --gpu-format ptx` | Portable PTX assembly |
| AMD ROCm | `--backend gpu --gpu-format rocm` | AMDGPU code object |
| WebGPU | `--backend gpu --gpu-format wgsl` | Browser and native WGSL |
## Kernel Rules and Common Errors
Keep `@gpu` kernels pure numeric functions with no heap allocation or string formatting.
Always annotate in-place output buffer mutations with `@allow_mutation(...)`.
## Step-by-Step: SAXPY and Pixel Brightness with Host Parity Check
1. Run `book_saxpy` over 4 lanes and compare each lane against a host reference formula.
2. Run `book_brighten` over a pixel row with `255.0` saturation clamping.
3. Compile the same file to WGSL, SPIR-V, PTX, or ROCm without changing kernel code.

Read the full [GPU Programming Guide](../guides/gpu-programming.md) for `.shared` memory and profiling.
## Exercise
Change `gain` from `1.5` to `2.0` and assert that pixel `200.0` clamps to `255.0`.

```prpl
use `std/gpu`

@gpu
@allow_mutation(`in-place SAXPY output buffer update on GPU`)
fn book_saxpy(i: int, a: float, x: float[], mut y: float[]) { y[i] = a * x[i] + y[i] }

@gpu
@allow_mutation(`in-place pixel brightness clamp on GPU`)
fn book_brighten(i: int, gain: float, pixels: float[], mut out: float[]) {
    let scaled = pixels[i] * gain
    out[i] = scaled > 255.0 ? 255.0 : scaled
}

test `GPU SAXPY Compute Kernel` {
    let x = [1.0, 2.0, 3.0, 4.0]
    let y_init = [10.0, 20.0, 30.0, 40.0]
    @allow_mutation(`host staging output vector for GPU SAXPY`)
    let mut y = [10.0, 20.0, 30.0, 40.0]
    gpu.run(book_saxpy, 4, 2.0, x, y)
    for i in 0..4 {
        let expected = 2.0 * x[i] + y_init[i]
        assert(y[i] == expected, `GPU lane matches host reference`)
    }
    let pixels = [40.0, 120.0, 200.0, 250.0]
    @allow_mutation(`host staging buffer for GPU brightness kernel`)
    let mut bright = [0.0, 0.0, 0.0, 0.0]
    gpu.run(book_brighten, 4, 1.5, pixels, bright)
    assert(bright == [60.0, 180.0, 255.0, 255.0], `brightness kernel saturates at 255.0`)
    print(`gpu_saxpy={y} bright={bright}`)
}
```

Output:

```text
gpu_saxpy=[12.0, 24.0, 36.0, 48.0] bright=[60.0, 180.0, 255.0, 255.0]
```

Verified test: `GPU SAXPY Compute Kernel` (`75521e5b5711`).
