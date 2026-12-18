# Specification: Backend Facade And Targets

## Purpose

Define how compiler backends advertise target capabilities and match the reference VM.

## Requirements

### Requirement: Capability-advertising compiler backend facade
The compiler SHALL expose a unified backend facade consuming PIR and dispatching to pluggable backend adapters (`BACKLOG.md` §12.2). Each adapter SHALL declare its supported capabilities (threads, heap, spill, GPU, numeric widths, SIMD, sandboxing) and SHALL be selectable via `[build] backend` in `pkg.toml`, per-stage in `cluster.toml`, or `--backend` CLI flag.

#### Scenario: Unsupported target capability rejected cleanly
- **WHEN** a program using `@gpu` or disk spill targets an adapter whose capability manifest declares `gpu = false` or `spill = false`
- **THEN** the backend facade fails compilation with a clear diagnostic before code emission

### Requirement: VM-oracle byte-for-byte differential equivalence gate
Every backend adapter (C11, Cranelift JIT, LLVM, WASM, GPU) SHALL produce byte-for-byte identical stdout, stderr, exit codes, and fault codes (`F001`–`F009`) to the reference VM oracle across the full conformance suite and both books (`S-PER-3`, `S-CNF-1`, `BACKLOG.md` §4).

#### Scenario: Backend output divergence blocks promotion
- **WHEN** any compiled binary or JIT execution produces output or exit status differing from the VM oracle on any conformance test, book recipe, or differential fuzz case
- **THEN** the build gate fails and the adapter MUST NOT be promoted as default

### Requirement: Portable C11 native and embedded backend adapter
The compiler SHALL provide a C11 backend adapter emitting strict, warning-free ISO C11 (zero signed-overflow UB, checked integer arithmetic trapping with `F002`, checked indexing trapping with `F003`, `sizeof`/`offsetof` matching `S-L3-3`, zero-overhead `extern fn` C calls per `S-L3-9`, and stackless state machines for waiting functions per `S-EXE-1`). It SHALL support cross-compilation from a single host to Linux, macOS, and Windows on x86-64, ARM64, and RISC-V 64 (`R-BLD-1`), static single-binary linking by default, and a `no_std` embedded profile with fixed slab memory, no OS, no spill, and no threads (`R-BLD-3`).

#### Scenario: Native static binary matches VM across targets
- **WHEN** `prpl build --target x86_64-unknown-linux-musl` or `--target aarch64-unknown-linux-musl` compiles a package
- **THEN** the resulting statically linked binary executes without external runtime dependencies and matches the VM oracle byte for byte

#### Scenario: Embedded profile rejects unsupported runtime features
- **WHEN** a package compiles with `--profile embedded`
- **THEN** the compiler uses the fixed slab runtime with zero OS syscalls, forbids disk spill and threads, and emits telemetry only to an in-memory ring buffer

### Requirement: Cranelift Tier-1 JIT, REPL, and LLVM Tier-2 optimizer and WASM adapters
The compiler SHALL provide a Cranelift adapter for fast Tier-1 JIT compilation and interactive REPL execution (`R-BLD-7`) and an LLVM adapter for Tier-2 peak optimization, SIMD vectorization of array math and pure `cap` loops (`R-BLD-5`), and WebAssembly builds targeting both WASI and browser environments (`R-BLD-2`).

#### Scenario: Proven optimization passes preserve semantics
- **WHEN** Tier-2 optimizations (inlining, stack escape promotion, proof/assert-backed bounds-check elimination, constant folding, pipeline stream fusion, SIMD vectorization) run on PIR (`R-BLD-6`)
- **THEN** every transformation preserves exact overflow/fault/float-tree semantics and passes both VM differential tests and Alive2/Z3 validation

#### Scenario: WebAssembly build executes conformance suite under WASI
- **WHEN** `prpl build --target wasm32-wasip2` compiles conformance programs
- **THEN** the resulting `.wasm` modules pass all OS-applicable conformance tests with identical output to the VM

### Requirement: GPU kernel compilation adapter
The compiler SHALL lower `@gpu fn` PIR functions to SPIR-V and PTX (`S-L3-5`, `S-L3-6`), sharing exact `@pack`/`@align` record layouts between host and device and suspending the calling PRPL task until kernel completion.

#### Scenario: GPU kernel shares host struct layout and executes deterministically
- **WHEN** host code invokes `gpu.run(saxpy, n, a, x, y)` on pinned buffers
- **THEN** the kernel executes on the target GPU backend (or verified software Vulkan/SPIR-V runner in CI) with identical numerical results to the VM oracle

### Requirement: Multi-solver SMT-LIB2 prover backend
The compiler SHALL lower `prove` blocks from PIR to standard SMT-LIB2 (`S-VER-1..5`), mapping `int` and Level 3 sized integers to exact bit-vectors, floats to IEEE 754 FP theories, and unrolling loops to `@bound(n)` (default 8), solving via Z3 (default) or cvc5 and printing concrete counterexamples in plain English (<=20 words per sentence).

#### Scenario: Overflow bug caught with concrete counterexample
- **WHEN** `prpl prove` runs on a function that can overflow 64-bit signed `int`
- **THEN** the SMT-LIB2 backend returns `"counterexample"` with exact input values triggering the `F002` obligation

### Requirement: Bit-for-bit reproducible builds
The compiler SHALL produce bit-for-bit identical output artifacts (identical SHA-256) given identical source trees, `prpl.lock`, toolchain version, and build target (`R-BLD-8`), stripping timestamps, absolute build paths, and non-deterministic map iteration order.

#### Scenario: Dual-environment build produces identical SHA-256
- **WHEN** the same package and `prpl.lock` are built in two different directories and timestamps
- **THEN** both builds produce binaries with the exact same SHA-256 digest


### Requirement: Zero silent miscompilation and hardened Embedded, WASM, GPU, and Cranelift target contracts
Every compiler backend SHALL fail explicitly on unsupported constructs rather than silently emitting wrong code, dropping statements, or fabricating placeholder kernels:
- **C11 fast-path & runtime soundness:** `BinOp::Div`, `AssignOp::Div`, `UnaryOp::Neg`, and `abs` SHALL use checked `F002`/`F004` helpers (never emitting `+` for `/` or signed overflow UB); `fprintf` SHALL never pass PRPL messages as C format strings; `matmul` SHALL bounds-check every row; `testing.run`/`tempdir` SHALL use `execvp`/`mkdtemp` (zero `system()` shell injection); C11 SHALL achieve full parity with `prpl-vm` across core type methods and pure `std/*` modules.
- **32-bit-safe Embedded `no_std` (`--profile embedded`):** Embedded runtimes SHALL use 8-byte `uint64_t` realloc headers, `_Alignas(8)` slab storage, 32-bit-safe `%zu` formatting, `_Noreturn` fault/exit traps (zero UB fall-through), full runtime global reset across repeated `prpl_embedded_run()` calls, static `TargetProfile::Embedded` rejection of hosted/OS modules (`E015`), strict compiler-rt symbol allowlisting permitting declared HAL `extern fn`s, and real bare-metal Cortex-M4/RV32 link + QEMU verification.
- **Hardened WASM & Browser Runtime:** `wasm_freestanding.rs` SHALL fix 32-bit `realloc`/`%zu`/`exit()`/re-run reset/16 MiB BSS bloat; WASI targets SHALL either emit genuine WASI Preview 2 Components via `wasm-tools` or be named `wasm32-wasip1` honestly with Component Model upgrade path documented; `prpl-backend-wasm-lite` SHALL reject unsupported PIR constructs with explicit `Err(...)` instead of dropping/zeroing, enforce `F002` overflow traps, short-circuit `and`/`or`, size linear memory dynamically, and inject a loop/call fuel global; Browser IDE execution SHALL run inside a Web Worker with a Stop button and timeout (preventing main-thread freezes), fix `testing.tempdir()` on `wasm32`, support multi-file `files_json` across all tools, implement `LspServer` `didClose`, and optimize `.wasm` bundle size.
- **Honest v1.0 GPU Adapter (`prpl-backend-gpu`):** PIR SHALL preserve `PirFn.is_gpu`; `prpl-backend-gpu` SHALL delete the silent `2*x+1` fallback, enforce SPIR-V `gid.x < n` bounds checks (`PushConstant`), PTX `%ctaid.x * %ntid.x + %tid.x` + `.reqntid`, `validate_spirv_words` header/bound validation, and `vkCmdPipelineBarrier` in Vulkan test harnesses; `prpl build --backend gpu` SHALL emit validated `.spv`/`.ptx` for verified kernels (including `saxpy`) and error cleanly on unsupported ops, with transparent, bug-free CPU fallback in `prpl run` (live Vulkan/CUDA host dispatch scoped explicitly to v1.1).
- **Honest Cranelift & REPL Scope:** Under `#![forbid(unsafe_code)]`, `prpl-backend-cranelift` SHALL be scoped honestly as AOT object emission + stateful interactive `prpl repl` (with prompt, banner, and incremental env state that never replays prior side effects).

#### Scenario: 32-bit embedded and freestanding WASM survive realloc growth, faults, and repeated runs
- **WHEN** a PRPL program grows lists/strings via `realloc`, triggers `F002`/`F004`/`F008` faults, and executes multiple `prpl_embedded_run()` / `prpl_main()` invocations on 32-bit targets
- **THEN** zero bytes are lost on `realloc`, faults trap cleanly without UB fall-through, and subsequent runs start with clean, uncorrupted state

#### Scenario: Infinite loop in Browser WASM-JIT cannot freeze the browser tab
- **WHEN** a user runs `for true { }` in the Browser IDE under WASM-JIT or Tier-0 VM
- **THEN** execution runs in a Web Worker, traps cleanly on fuel exhaustion (`F006`) or Stop-button termination, and keeps the browser UI responsive

#### Scenario: Canonical saxpy @gpu fn emits bounds-checked SPIR-V and multi-CTA PTX via CLI
- **WHEN** a developer runs `prpl build --backend gpu` on a `@gpu fn saxpy` program
- **THEN** `prpl` verifies exhaustive `E022` purity and `capabilities.gpu`, emits valid bounds-checked SPIR-V and multi-CTA PTX, and rejects any unsupported `@gpu` body explicitly without fabricating a dummy kernel
