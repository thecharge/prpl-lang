# PRPL Capability Examples

Every example below is standalone and verified automatically by `./scripts/verify_examples.sh`.

| # | Example | Capability |
| --- | --- | --- |
| 01 | `01_hello.prpl` | Level 1 Hello World, functions, string interpolation |
| 02 | `02_types_strings_slices.prpl` | Core Day-1 types, pure raw `` `...` `` strings, iterable/streamable `text`, unified `..`/`..=` slices, nested destructuring |
| 03 | `03_errors_enum_is.prpl` | Level 1 `enum`, `if ... is` flow narrowing, `T or E` error handling |
| 04 | `04_validation_as.prpl` | `type` constraints and streaming `as T` schema validation |
| 05 | `05_mem_limit.prpl` | Unit-typed `mem.limit(14<MB>) { ... }` zero-storage boundary |
| 06 | `06_memory_backends/` | `tree`/`slab`, `spill_policy = "forbid"`, `isolation = "isolated_arena"` via `pkg.toml` + `cluster.toml` |
| 07 | `07_ring_and_board.prpl` | Flat-memory `queue.ring(cap)` (`Ring<T>`) and MVCC `board.open()` (`Board<T>`) |
| 08 | `08_cap_concurrency.prpl` | Structured `for ... cap 4` parallel loops with ordered `yield` |
| 09 | `09_defer_cleanup.prpl` | Deterministic LIFO `defer` cleanup |
| 10 | `10_streams_and_pipelines.prpl` | Lazy `yield` generators and `|>` stream pipelines |
| 11 | `11_physical_units.prpl` | Compile-time dimensional unit algebra (`float<m/s>`) |
| 12 | `12_prove_smt.prpl` | Formal SMT verification (`prpl prove` with vendored Z3) |
| 13 | `13_gpu_kernel.prpl` | Pure `@gpu` SAXPY compute kernel (`--backend gpu` SPIR-V & PTX) |
| 14 | `14_distributed_stage_checkpoint.prpl` | Distributed `@stage("scan")` + `@checkpoint` / `prpl resume` |
| 15 | `15_otel_observability.prpl` | End-to-end OpenTelemetry (`@span`, `--otel file`) |
| 16 | `16_wasm_target.prpl` | WebAssembly compilation (`--target wasm32-wasip1`) |
| 17 | `17_embedded_no_std.prpl` | Bare-metal `no_std` embedded target (`--profile embedded`) |
| 18 | `18_rootless_container/` | Minimal rootless `FROM scratch` OCI container (`--container`) |
| 19 | `19_jq_streaming_json.prpl` | Bounded-memory zero-DOM streaming JSON (`jq` alternative) |
| 20 | `20_python_arrow_interop/` | PyO3 + Arrow/Parquet zero-copy schema validation |
| 21 | `levenshtein/` | Pure PRPL unboxed 2-row Wagner-Fischer (`text.byte_at`, `fill`, `tree`/`slab`/`heap`) |
| 22 | `levenshtein_myers/` | Pure PRPL 64-bit `std/bits` Myers bit-parallel + `for ... cap 16` (`0.66 ms`, `0.50 MB` RSS) |
