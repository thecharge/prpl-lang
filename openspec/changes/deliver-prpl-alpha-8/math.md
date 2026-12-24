# Scalar math checks

## Array loop inspection

See the [seven-element comparisons](arrays.md) for the numerical results.
The `prpl build --level 2 --optimize` output for `tests/language/array_odd.prpl` returned fourteen true values.
The stripped Linux x86-64 binary had SHA-256 `cb90338a8a98cfff5aa51170129f5284fd6b2bb037fe55a388acfbb379fc5940`.
For source locations, emit C with `prpl build --level 2 --emit-c tests/language/array_odd.prpl -o odd.c`.
The generated C had SHA-256 `6314c6b4357ba5cd048c2565d98dceaffe28c21b47e8004d8ba57209b2789aa3`.

The local inspection used `target/peripheral-check.nQ4EGfwS`.
Compile with `gcc -O2 -g odd.c -lm -pthread -o odd.gcc` and inspect `objdump -dl --disassemble=pv_num_calculate odd.gcc`.
GCC 13.3 produced fourteen true values and emitted scalar mulss and mulsd instructions.
The generated binary and unary loops still call pv_num_item and pv_num_put with tagged values.
The loops call native routines directly. Removing the per-element tags and checking vector instructions remain performance work.
The GCC symbol inspection only covers that separate build.

This receipt covers the Linux x86-64 checkout and its Chromium WASM build.
Use `bash scripts/verify_scalar_math.sh target/debug/prpl` and `node web/test_scalar_math.mjs` after rebuilding both.
The [delivery script](../../../scripts/verify_delivery.sh) runs both checks.

## Operations and precision

The [catalog](../../../crates/prpl-stdlib/src/math.rs) defines 38 operations with 76 public names under `std/math`.
Plain methods use binary64. The `_f32` forms round inputs to binary32 before computing and return a widened binary32 result.
The second argument to `ldexp` stays an integer. The `frexp` result has a fraction and an integer exponent.
Trigonometric functions take radians. Passing metres produces E012. The original radians integration test passed.

The [fixture generator](../../../tests/language/math/oracle.py) uses [gmpy2 contexts](https://gmpy2.readthedocs.io/en/latest/contexts.html) and [MPFR](https://www.mpfr.org/mpfr-current/mpfr.html).
Versions 2.2.1 and 4.2.1 regenerated all [816 cases](../../../tests/language/math/scalar.txt).
The table SHA-256 is `0d5441d953c90a7cf2ffaf62cc9fa8da0999c851364a7baaba378cc9b7af7650`.
Directed 256-bit endpoints must agree after nearest-even rounding. A deliberate disagreement stops generation.
Adjacent representable values use the target format. At infinity the inward neighbour is the largest finite number.

| Result | Required comparison at each width |
| --- | --- |
| `abs copysign floor ceil trunc round_even sqrt fma nextafter ldexp frexp` | Exact finite bits and decomposition exponent |
| Other finite normal outputs | At most two representable steps from the reference |
| Nonzero subnormal outputs | Same sign and nonzero. Absolute error at most two minimum subnormals, or zero for exact operations. |
| Zero and infinity | Exact sign and classification |
| NaN | Classification only |

For the fusion counterexample take δ equal to 2⁻¹³ for binary32 or 2⁻²⁷ for binary64.
Multiply 1 + δ by 1 − δ and subtract 1.
The rounded product gives zero after subtraction. Single rounding gives −δ².
The sine, cosine and tangent cases include the nearest input to (2ⁿ + 1)π/2 and both neighbours.
The exponents are 16, 54 and 100. Sampled bounds only cover these fixtures.

## Execution evidence

| Consumer | Observed provider and results |
| --- | --- |
| [Linux VM](../../../crates/prpl-vm/src/builtins_rt/scalar_math.rs) | Rust libm 0.2.16 passed 816 cases. The signed log form fixed a gamma approximation near the first poles. |
| [Linux native](../../../tests/hooks/test_scalar_math.py) | Zig C11 and the target math library passed all 816 through each shared library, default and optimized. |
| [Chromium](../../../web/test_scalar_math.mjs) | Chromium 156.0.8078.47 passed 816 through the WASM VM. The tested module had no named trigonometric or square-root imports. |
| [LLVM](providers.md) | All 816 scalar cases passed through the LLVM command after correcting backend selection. |

The six host tests include a dynamic square root using the argument count.
The optimized Linux executable returned 2.0 for four arguments and occupied 63,616 bytes without dynamic dependencies.
An independent unstripped GCC link retained `sqrt` and omitted the sampled trigonometric, logarithmic, gamma and decomposition symbols.
No general binary size guarantee follows from this program.

The text Decimal API rejected floating inputs for all nine methods.
Adding one to 9007199254740992 preserved the last digit until explicit conversion.
Direct Decimal input to `math.sqrt` produced E005. An explicit cast returned 3.0.
The existing native Decimal and module suites passed four tests including overflow recovery.

## Existing builtins

The [builtin inventory](../../../crates/prpl-stdlib/src/builtins.rs) has 56 entries.
The [catalog suite](../../../crates/prpl-cli/tests/builtin_reference.rs) walks each entry and checks its positive and negative program.
All eight suite tests passed after isolating hosted math helpers from freestanding C.
The earlier run failed to compile freestanding formatting code because it referenced unavailable C math functions.

| Numeric family | VM and both native modes | GPU call lowering |
| --- | --- | --- |
| `abs sqrt round floor min max div` | Passed | None |
| `decimal float int` | Passed | None |
| `dot_i8 norm2_i8 sum mean matmul` | Passed | None |
| `len byte_len crc32 sizeof offsetof` | Passed | None |
| `now now_ms now_ns` | Passed | None |
| All other registered builtins | Passed catalog programs | None |
| All 76 new scalar methods | Passed independent table | None |

These are whole program outcomes. A compiler can fold a constant or remove a call.
The GPU purity checker admits some bare operations such as `sqrt` that lack device code generation.
Inspect the lowerer before promising availability. A host fallback cannot establish device support.

## Device boundary

The [device lowerer](../../../crates/prpl-backend-gpu/src/lib.rs) recognizes affine integers, SAXPY and binary array operations.
The checker now resolves a math operation, arity and precision before device admission.
Unknown, binary32 and binary64 square root calls in GPU code all produced E022.
No CUDA, HIP, Vulkan, WebGPU or physical MCU result follows from these checks.
Array kernels, target-specific performance and other operating systems need separate evidence.

## Fixed scalar kernels

Sections 16.10 and 35.59 through 35.65 use the seven board budgets and the existing signed byte contract.
A four-element list program using `dot_i8`, `norm2_i8` and clamps exceeded both CH32V003 linker limits.
The first scalar prototype took eight arguments. The package checker rejected it with E017.
The [library](../../../runtime/embedded/fixed.prpl) now takes two samples, two weights and a caller-owned integer accumulator.
`clamp_i8` clips each input to [-128,127]. `mac2_i8` adds the two widened products to the running sum.
The caller can reuse one integer across each pair. The kernel allocates no lists or variable workspace.
The library SHA-256 is `992e8d099919ea9ce910e3633d805b8943b057b97edf6c66ea62f95bab85e02c`.

Run `target/debug/prpl test --vm runtime/embedded/fixed_test.prpl` and repeat without `--vm`.
Both tests passed in both VM memory modes and native C11. The extreme pair sums over four inputs were 65536 and -65024.
The [example](../../../examples/embedded_mcu/fixed_math/main.prpl) produced -264, 32526, -128 and 127 in the VM and each CPU emulator.
Its SHA-256 is `407a8743d7a18563726ff3048f1f425e8013409aa2cafb5af0058d8df9295445`.

| Preset | Linked flash bytes | Static bytes | Stack reserve bytes |
| --- | ---: | ---: | ---: |
| ch32v003 | 10520 | 1240 | 768 |
| ch32v307 | 8944 | 38312 | 4096 |
| esp32c3 | 8956 | 21928 | 4096 |
| esp32c6 | 8944 | 38312 | 4096 |
| rp2040 | 7932 | 21920 | 4096 |
| stm32f4 | 6648 | 38304 | 4096 |
| stm32h7 | 6640 | 71072 | 4096 |

Run `uv run --no-project --with pyelftools==0.32 --with unicorn==2.1.4 python -B tests/hooks/test_pwm_firmware.py target/debug/prpl -v`.
The CH32V003 reset image reached a stack depth of 312 bytes with 40 spare bytes outside the reserve.
The original PWM image still returned 5500 and rejected an oversized slab.
Repeat with [test_mcu_math.py](../../../tests/hooks/test_mcu_math.py) for the other six links and all seven refusal tests.
These six use generic CPU memory maps and start at the function entry. Each link checked its board limits and unresolved symbols.
The tests checked the unused memory gap for writes and compared the results against independent integer arithmetic.
All seven presets refused `std/math` imports for `sqrt_f32` and `abs_f32` with E015 at line one.
No object appeared until the corrected integer program compiled. No software or hardware f32 route is qualified here.
Physical startup, board addresses and device timing remain unverified.

## SIMD dispatch and ordering

Sections 17.1 through 17.7 and 17.9 use the scalar contracts above and [array layout checks](arrays.md).
Before repair two packed floating paths returned 3 for [1e16,1,-1e16,2,0,0,0,0] times eight ones.
Source order gives 2. Both [packed loops](../../../crates/prpl-backend-c11/c_src/packed_product.c) now multiply lanes independently and add rounded products in order.
The new GCC sanitizer run initially faulted on an aligned vector store into temporary storage.
An explicit 64-byte alignment for the eight doubles fixed that fault. Inputs may still be unaligned.

Run `cargo test --locked -p prpl-backend-c11 --lib` and `python3 -B tests/hooks/test_array_simd.py target/debug/prpl -v`.
All 76 library tests and three host tests passed.
Compiler SHA-256 `d599b80cd1b8b93af7e551b0c402d0cd4edfaa93623bb8736fe3ed78095adfcd` emitted the tested translation unit.
The [input](../../../tests/language/array_simd.prpl) has SHA-256 `cf96ede51abd5fbb38351c61a0aa9dcfa60f21923d97dba2244ab9104c5f93ce`.
The [native probe](../../../tests/hooks/array_simd.c) has SHA-256 `b1acc62ffebf180b747912351f15830d4855678f31db2c90e7bc13d04adb3aa2`.

* VM, C11, optimized C11 and LLVM matched Python for 14 sizes, reversed vectors, unaligned slices and squared norms.
  Guards rejected an aliased result, a length exceeding the i64 accumulator bound and an initial sum without headroom.
  The emitter declined both alias substitutions and a dependent second update.
* GCC ASan and UBSan and a separate optimized build passed 417 integer and 260 bitwise floating cases each.
  Lengths covered 0 through 129, both neighbours of 1536, 65536 and 131072, and each boundary itself.
  Only supported code ran. The host selected VNNI. Missing register state or feature bits selected a lower tier or scalar.
  Disassembly scoped to each kernel found YMM and ZMM vpmaddwd, ZMM vpdpbusd and vmulpd followed by vaddsd.
  The feature selector failed all four instruction searches as expected.
* Run `cargo bench --locked -p prpl-backend-llvm --bench tier2_simd_bench -- --quick`.
  Previously the native timer covered process launch while the VM ran inside the harness.
  The [benchmark](../../../crates/prpl-backend-llvm/benches/tier2_simd_bench.rs) now checks an independent dot product of 20001 signed byte pairs.
  The [kernel clock](../../../crates/prpl-backend-llvm/benches/packed_time.c) starts after constructing both vectors and stops before printing.
  Criterion recorded separate samples in `target/criterion`. Startup was 1.7643 microseconds and fresh VM execution took 12.057 milliseconds.
  Native process time was 2.2433 milliseconds. The isolated packed dot took 290.73 nanoseconds.
  These quick estimates test timer separation. They cannot establish a release speedup.

## Signed byte quantization

Section 17.8 follows the [vector example](../../../examples/vector_db/kernel/hnsw_sq8.prpl).
`array.quantize_sq8(values, low, high)` takes a floating list and finite bounds with positive finite width and scale.
Use binary64 subtraction, multiplication by 254 divided by the width and addition of one half with separate rounding.
Truncate to an integer, subtract 127 and clip to [-127,127]. Map NaN to the low code as in the example.
Allocate one packed signed byte per output in native code and one integer list in the VM.
Use scalar execution on tagged inputs and tails. Restrict AVX2 to contiguous binary64 input on supported CPUs.
Compare every code exactly to the independent scalar implementation, including half steps and both neighbours.

Run `python3 -B tests/hooks/test_array_simd.py target/debug/prpl -v`.
All four tests passed on compiler SHA-256 `76fe17c700a3d5cdc1ff8e5e2b8d0255b6763f32018ce330ae110ac9fd79de1e`.
The [source](../../../tests/language/array_sq8.prpl) has SHA-256 `9a678002d0debe71ed5aa6fbb3028293d7aa6ab727ed3f9bc68cb56f788dd072`.
The updated native probe has SHA-256 `32970d2a62d424eb5f0c1b40ce01edc36b7e68ea5b2d22a6583f8d0d2805002d`.

* VM, C11, optimized C11 and LLVM agreed with Python and the example functions at two scales.
  The example uses yield, so the comparison requires level two.
  Chromium passed six output checks after rejecting three bad ranges and a boolean list.
  The hosted module failed with E015 for ESP32-C61 and E022 inside a GPU kernel.
* ASan and UBSan and an optimized build each checked every prefix of 768 values, including all 254 ties.
  Disassembly of the AVX2 function showed the packed conversion. The independent feature selector lacked that instruction.

## 31.20 · See the selected function

Run the [dot product lesson](../../../docs/guides/targets-and-os.md) on Linux x86-64.
The [probe](../../../tests/hooks/simd_lesson.c) records GCC function entries from the emitted program.
A second build disables tracing and automatic vectorization. The explicit vector kernels remain enabled.
The [test](../../../tests/hooks/test_array_simd.py) checks instructions inside each kernel and validates all ten sums independently.
On this tier 3 host, lengths 15, 16, 32 and 64 selected scalar, AVX2, AVX-512 and VNNI respectively.
The 65th pair added −60, taking 1714 to 1654. The VM printed the same results.

The installed compiler with digest `69e01e70abd57711aed71cf286a3851fddb587cde4911996f2c1f802f9985232` produced the example timings.
For 65 pairs the scalar and dispatched means were 32.76 and 4.86 ns over 100,000 calls each.
The debug compiler replay measured 31.43 and 4.70 ns. All seven array SIMD tests then passed.
This measures repeated calls with resident input. It excludes process startup and input construction.
