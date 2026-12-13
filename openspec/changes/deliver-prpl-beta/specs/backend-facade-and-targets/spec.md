## ADDED Requirements

### Requirement: Conditional C11 static linking and fixed `macos-aarch64` cross-build (`Gap 22`)
The C11 backend (`prpl-backend-c11`) SHALL decouple HTTP, TLS, and SQLite runtime compilation from programs that do not import `std/http` or `std/db`, fix missing `<strings.h>` / `strncasecmp` declarations on macOS targets, map `macos-aarch64` and `macos-arm64` consistently, and write build outputs atomically via a temporary file so failed compilations never leave zero-byte output files.

#### Scenario: Pure CLI and `macos-aarch64` hello builds omit HTTP/TLS/SQLite and fail atomically (`B17a`)
- **WHEN** `prpl build --target macos-aarch64 examples/01_hello.prpl -o hello-mac` and `prpl build examples/prpl_grep/main.prpl` compile programs without `std/http` or `std/db`
- **THEN** `hello-mac` compiles cleanly with valid Mach-O headers and zero HTTP/TLS/SQLite symbols, `prpl-grep` stays under 300 KiB stripped with zero `sqlite3_`/TLS symbols, and any intentional compile error leaves zero partial output files on disk.

### Requirement: C11 `#line` source-map emission for DWARF debugging (`Gap 15`, `Gap 37`)
When `BuildOptions.debug_info` is enabled (`prpl build -g`), the C11 backend SHALL emit `#line <prpl_line> "<prpl_file>"` directives before lowered statements and function bodies so DWARF debuggers and runtime fault handlers map machine PCs directly back to `.prpl` source lines.

#### Scenario: Emitted C11 with `-g` maps back to `.prpl` source file (`B13b`)
- **WHEN** `prpl build -g --emit-c app.prpl` runs
- **THEN** the generated C11 source contains valid `#line` directives pointing to `app.prpl` and compiles cleanly with `-g -O0`.

### Requirement: Per-unit incremental compilation and hot-loop/regex/query performance (`Gap 28`)
The build cache (`crates/prpl-backend-c11/src/cas_cache.rs`) SHALL cache compiled object units (`.o`) keyed by per-module/per-function alpha-normalized PIR digests plus precompiled runtime archives, bringing single-constant edit rebuild median to `<= 150 ms` (down from the `706 ms` 90× cliff) with asserted unchanged-unit cache hits. The compiler and runtime SHALL expand unboxed codegen, optimize `std/regex` DFA/SIMD paths so `prpl-grep` regex stays within `<= 2.0×` of `/usr/bin/rg` on the pinned regex corpus (down from `18.8×–27.1×`), optimize `prpl-jq` compound filter evaluation to `<= 2.0×` of `jq` on the 32 MiB filter corpus (down from `11.6×`), and separate VM from LLVM in `crates/prpl-backend-llvm/benches/tier2_simd_bench.rs`.

#### Scenario: Incremental constant edit and matched compute/regex/query benchmarks (`B04a`, `B05b`, `B21a`)
- **WHEN** a developer edits a single constant or function body in a multi-module project and runs `prpl build`, and runs matched benchmarks (`prpl-grep` regex, `prpl-jq` compound filter, unboxed compute, and Criterion SIMD)
- **THEN** unchanged units reuse cached `.o` objects (`<= 150 ms` median rebuild; corrupted cache entries are rejected and recompiled), restored edits match a clean build byte-for-byte, Criterion separates VM from LLVM timings, and matched regex (`<= 2.0×` vs `rg`) and compound-filter (`<= 2.0×` vs `jq`) medians pass on exact oracle-matching outputs.
