# `std/gpu`

Portable `@gpu` kernel dispatch across host VM, Vulkan SPIR-V, CUDA PTX, ROCm, and WGSL.

## When to use

Use `std/gpu` to run data-parallel numeric kernels across CPU or GPU backends.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `gpu` | Yes | Yes | Yes | - | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `run` | `gpu.run(kernel, count: int, ...args): void` | Run a pure @gpu kernel for each index on the host. |
| `dispatch` | `gpu.dispatch(provider: text, kernel, count: int, ...args): record` | Run and return requested, provider, count and reason. Use auto for fallback or cpu to select the host. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid launch counts or missing `gpu` capability return a fault or error.
- **Complexity:** Dispatch scales linearly with workgroup count `O(n / threads)`.

## Runnable example

```prpl
use `std/gpu`
@gpu
@allow_mutation(`scale output lane in place`)
fn scale2(i: int, inp: float[], mut out: float[]) {
    out[i] = inp[i] * 2.0
}
@allow_mutation(`staging buffer`)
let mut out = [0.0, 0.0]
gpu.run(scale2, 2, [3.0, 5.0], out)
assert(out == [6.0, 10.0], `gpu.run executes kernel lanes`)
print(out)
```

Back to [Standard Library Index](index.md).
