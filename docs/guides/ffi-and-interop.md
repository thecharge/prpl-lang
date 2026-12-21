# FFI and Multi-Language Interop (C and Python)

PRPL compiles directly to native shared libraries (`.so` / `.dylib`) with a generated C header (`.h`).
Call PRPL functions from C, C++, Python (`ctypes`), Go (`cgo`), or Rust without a VM or runtime wrapper.

## 1. Build a Shared Library and C Header

Export any PRPL function with `export fn` and build with `--shared`:

```prpl
// math_lib.prpl
export fn add_scaled(a: int, b: int, scale: int): int {
    return (a + b) * scale
}
```

Compile the native shared library and header:

```bash
prpl build --shared --optimize math_lib.prpl -o libmath_lib.so
```

The compiler produces two files:
- `libmath_lib.so` (or `.dylib` on macOS)
- `libmath_lib.h` with thread-safe one-time runtime initialization and C function signatures.

## 2. Call PRPL from Python (`ctypes`)

Load the shared library in Python with zero external packages:

```python
import ctypes

lib = ctypes.CDLL("./libmath_lib.so")
lib.prpl_add_scaled.argtypes = [ctypes.c_int64, ctypes.c_int64, ctypes.c_int64]
lib.prpl_add_scaled.restype = ctypes.c_int64

print(lib.prpl_add_scaled(10, 5, 3))  # 45
```

## 3. Call PRPL from C

Include the generated header and link against the shared library:

```c
#include <stdio.h>
#include "libmath_lib.h"

int main(void) {
    printf("result = %lld\n", (long long)prpl_add_scaled(10, 5, 3));
    return 0;
}
```

```bash
cc main.c -L. -lmath_lib -Wl,-rpath,. -o call_prpl && ./call_prpl
```

## 4. Production Example: Byte-Level BPE Tokenizer (`examples/bpe_tokenizer`)

`examples/bpe_tokenizer` compiles PRPL's `std/bpe` engine into a shared `.so` library and exposes a Python `ctypes` wrapper (`examples/bpe_tokenizer/python/prpl_bpe.py`).

Run the head-to-head benchmark against Hugging Face `tokenizers` and OpenAI `tiktoken`:

```bash
python3 examples/bpe_tokenizer/bench_bpe.py
```

See the verified throughput receipt in the [Performance Lab](../benchmarks.html).

## 5. Error Handling Across FFI Boundaries

- Invalid inputs return explicit error codes or null pointers rather than unwinding across C frames.
- Every shared library initializes its C11 runtime atomically on first call (`atomic_exchange`).
- Keep buffer lifetimes explicit: pass caller-owned output buffers for zero-copy array returns.
