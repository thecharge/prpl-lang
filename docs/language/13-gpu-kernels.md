# Chapter 13: GPU Compute Kernels (CUDA, ROCm, SPIR-V, WGSL)
Write portable compute kernels once with `@gpu`.
Target NVIDIA CUDA PTX, AMD ROCm HIP, Vulkan SPIR-V, or WebGPU WGSL.
> **Why PRPL does this:** One typed `@gpu` kernel runs on the host VM and targets four GPU backends.
## GPU Targets
| Backend | Flag | Output |
| :--- | :--- | :--- |
| Vulkan | `--backend gpu --gpu-format spirv` | Binary `.spv` compute shader |
| NVIDIA CUDA | `--backend gpu --gpu-format ptx` | Portable PTX assembly |
| AMD ROCm | `--backend gpu --gpu-format hip` | HIP / AMDGPU code object |
| WebGPU | `--backend gpu --gpu-format wgsl` | Browser and native WGSL |
## Common Errors
Using `@gpu` without Level 3 fails with `E030`. Omitting `@allow_mutation(...)` on output buffers fails with `E018`.
Read the full [GPU Programming Guide](../guides/gpu-programming.md) or [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvZ3B1YApAZ3B1CkBhbGxvd19tdXRhdGlvbihgY2xhbXAgcGl4ZWxzYCkKZm4gYnJpZ2h0ZW4oaTogaW50LCBnOiBmbG9hdCwgc3JjOiBmbG9hdFtdLCBtdXQgZHN0OiBmbG9hdFtdKSB7IGxldCBzID0gc3JjW2ldICogZzsgZHN0W2ldID0gcyA-IDI1NS4wPyAyNTUuMDogcyB9CkBhbGxvd19tdXRhdGlvbihgb3V0YCkKbGV0IG11dCBvdXQgPSBbMC4wLCAwLjBdCmdwdS5ydW4oYnJpZ2h0ZW4sIDIsIDIuMCwgWzEwMC4wLCAyMDAuMF0sIG91dCkKYXNzZXJ0KG91dCA9PSBbMjAwLjAsIDI1NS4wXSkKcHJpbnQob3V0KQo&level=3).
## Exercise
Change `gain` from `1.5` to `2.0` and assert that pixel `200.0` clamps to `255.0`.
<details><summary>Show solution</summary> `gpu.run(book_brighten, 4, 2.0, pixels, bright); assert(bright[2] == 255.0)`</details>

```prpl
use `std/gpu`

@gpu
@allow_mutation(`in-place SAXPY output buffer update on GPU`)
fn book_saxpy(i: int, a: float, x: float[], mut y: float[]) { y[i] = a * x[i] + y[i] }

@gpu
@allow_mutation(`in-place pixel brightness clamp on GPU`)
fn book_brighten(i: int, gain: float, pixels: float[], mut out: float[]) {
    let scaled = pixels[i] * gain
    out[i] = scaled > 255.0? 255.0: scaled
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

Verified test: `GPU SAXPY Compute Kernel` (`62c90eac140a`).
