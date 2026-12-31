## ADDED Requirements

### Requirement: Modular compiler crates, precompiled runtime archive, and 10-minute cold verify-all
The workspace SHALL extract `prpl-types` and `prpl-stdlib-meta`, gate `TAIL_DATA`/`TIME_DATA` by actual imports, externalize precompiled `libprpl_rt_<engine>.a` + `musl` sysroot, wire Cranelift direct object linking + per-function `.o` caching, and complete cold `verify-all` in `<= 10.0 min` without weakening any check.

#### Scenario: Cold single-file native build completes in under 500 ms using precompiled runtime
- **WHEN** `prpl build` compiles workload W1 against prebuilt `libprpl_rt_tree.a`
- **THEN** cold compile time is `<= 500 ms` with bit-for-bit output parity against the full C11 build

### Requirement: Lemire SIMD, bitset, Eisel-Lemire float, and FastRange kernels
The runtime and query engine SHALL implement hardware bit intrinsics (`std_bits.c`), full 651-entry Eisel-Lemire `fast_float` wired to `std_frame_csv.c`, branchless `FastRange`, Tier-0 `popcnt` SimHash + lossless `i32` centered SQ8 dot + ARM64 `vdotq_s32`, ASCII-fast-path SIMD UTF-8 + SWAR/AVX2 Stage-1 structural scanning, and zero-PGO hot/cold cluster layout + `StorageReuse`.

#### Scenario: Hardware bitset and Eisel-Lemire decimal parsing match scalar oracles bit-for-bit
- **WHEN** differential tests execute edge-case integers (`0`, `1`, `u64::MAX`) and IEEE-754 subnormals/midpoints across VM, C11, and LLVM
- **THEN** outputs match bit-for-bit with `>= 5x` CSV float parsing speedup and `>= 10x` bitset speedup

### Requirement: Vectorized matmul, unboxed loop helpers, warm mem.limit pages, embedded returned-list reclamation, and fill(-1) widening
The compiler and runtime SHALL:
- execute `std/array::matmul` across `i8`, `i32`, `f32`, and `f64` using tiled unboxed SIMD kernels (matching `dot_i8`-class per-dot throughput),
- recycle warm arena pages across repeated `mem.limit` scopes without per-round `munmap` thrashing,
- widen negative integer literal bounds in `fill(n, -1)` so mutated writes (`xs[0] = 5`) type-check identically to `fill(n, 0)`,
- lower `bits.clz`, `max([a, b])`, `math.log`, and `math.exp` inside unboxed native loops without boxed fallback, and
- reclaim lists promoted out of embedded `mem.limit` scopes when the enclosing loop iteration rewinds.

#### Scenario: Refreshed-build retest suite passes all 5 open/half-fixed cases
- **WHEN** the regression tests for `slow_matmul`, `slow_path_surprises`, `fill_minus_one`, `slow_helpers`, and `chip_limit_keeps` execute
- **THEN** 150x1024 `matmul` finishes in `< 20 ms` across all 4 dtypes, 500 `mem.limit` rounds issue `<= 16` `munmap` calls, `fill(n, -1)` accepts arbitrary `int` writes, all 4 loop helpers run within `3x` of a plain native loop, and embedded `mem.limit` returning a 100-int list completes 5,000 rounds within 32 KB RAM

### Requirement: Async-first standard library parity and 7-backend fail-closed contracts
The runtime and standard library SHALL initialize `async_reactor.c` top-level outside `http.serve` with `io_uring`/bounded pool offload, deliver `std/path`, `std/net`, `std/compress`, `std/ui`, `std/fixed`, and missing Day-0 primitives across `std/fs`, `std/os`, `std/http` (WHATWG Fetch/URL/WebSocket), `std/math` (`TargetSupport::ALL`), `std/iso`, `std/time`, `std/crypto`, `std/regex`, `std/bits`, `std/stats`, `std/sort`, `std/search`, `std/graph`, `std/text`, `std/bytes`, `std/data` (TOML), and `std/probe` (C11/LLVM), verified by differential parity and formal stdlib SMT/Quint proofs.

#### Scenario: Async-first stdlib and pure TargetSupport::ALL modules pass differential parity
- **WHEN** differential parity tests run across VM, C11, LLVM, Browser WASM, and fail-closed `wasm-lite`/`no_std` targets
- **THEN** all pure modules (`path`, scalar `math`, `bits`, `fixed`, `text`, `bytes`, `iso`, `ui` tokens) match bit-for-bit across hosted and pure targets and `backend_parity.py` passes at method granularity with zero `known_open_gaps`
