## ADDED Requirements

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
