---
name: prpl-ffi-interop
description: Call PRPL from C/C++/Python via --shared, extern fn, and Arrow, Parquet, or NPY data.
---

# PRPL FFI, Shared Libraries, and Data Interop

PRPL exports C-ABI functions with auto-generated headers and imports C symbols via `extern fn` at Level 3.
Declare `ffi = true` under `[capabilities]` in `pkg.toml` when calling external C libraries.

## Export, Extern, and Scientific Interop

- **Shared library**: `prpl build --shared --level 2 lib.prpl -o libmath.so` emits `libmath.so` and `libmath.h` for C11, C++, and Python `ctypes`.
- **Importing C symbols**: declare `@allow_unsafe(\`reason\`)` on `extern fn c_abs(x: int): int` (Level 3).
- **Zero-copy buffers**: pass strided numeric buffers across C++/NumPy. Exchange Arrow, Parquet, and NPY datasets with `std/frame` and `std/bytes`.

```prpl
@allow_unsafe(`C stdlib declaration example`)
extern fn c_abs(x: int): int

export fn add_scaled(a: int, b: int, scale: int): int {
    return (a + b) * scale
}

assert(add_scaled(10, 5, 3) == 45, `exported C-ABI function`)
```

## Rules

- ALWAYS audit `@allow_unsafe` declarations with `prpl sec --json` and `prpl audit`.
- NEVER pass unvalidated foreign pointers into safe PRPL buffers.
