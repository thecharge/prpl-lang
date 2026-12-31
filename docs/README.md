# PRPL Documentation

Welcome to the PRPL documentation hub.
Use the four quadrants below to learn, build, look up APIs, or study compiler internals.

## 3-Command Quickstart

### Linux

```bash
curl -fsSL https://github.com/thecharge/prpl-lang/releases/latest/download/install.sh | bash
export PATH="$HOME/.local/bin:$PATH"
prpl init hello && prpl test --vm hello/main_test.prpl
```

### macOS

```bash
brew tap thecharge/prpl-lang https://github.com/thecharge/prpl-lang.git
brew install thecharge/prpl-lang/prpl
prpl init hello && prpl test --vm hello/main_test.prpl
```

### Windows (PowerShell)

```powershell
irm https://github.com/thecharge/prpl-lang/releases/latest/download/install.ps1 | iex
prpl init hello
prpl test --vm hello/main_test.prpl
```

## 1. Tutorials and Tour (Learning-Oriented)

Start here to learn PRPL step by step with runnable examples.

- [PRPL Language Guide](language/index.md) — 16 runnable chapters from Hello World to native SIMD algorithms.
- [Chapter 0: Language Levels and Core Grammar](language/00-levels-and-grammar.md) — Progressive safety levels (`0` through `3`) and core syntax.
- [Chapter 1: Install and Hello World](language/01-hello-and-install.md) — Install the toolchain, scaffold a package, and run your first test.
- [Chapter 5: Schemas and Validation](language/05-schemas-and-validation.md) — Validate untrusted JSON and CSV data with typed schemas.
- [Chapter 11: Proofs and Targets](language/11-proofs-and-targets.md) — Combine unit tests, fuzzing, and Z3 formal proofs.
- [Browser IDE](https://prpl.sndv.xyz/ide/) — Run PRPL code and book exercises directly in WebAssembly with zero install.

## 2. How-To Guides (Task-Oriented)

Follow these focused guides to ship real workloads.

- [Editor and IDE Setup](guides/editor-and-ide-setup.md) — Configure VS Code, Cursor, Windsurf, Neovim 0.11, Helix, Zed, and Vim 9.
- [Embedded and Board Definitions](guides/embedded-and-boards.md) — Target ARM Cortex-M and RISC-V microcontrollers with `boards/*.toml` and QEMU.
- [GPU Programming](guides/gpu-programming.md) — Compile `@gpu` kernels to WGSL, SPIR-V, PTX, and HIP with parity checks.
- [Design System and TUI](guides/design-system-and-tui.md) — Share W3C DTCG tokens and Z3-verified layouts across TUIs and web apps.
- [HTTP Services](guides/http-services.md) — Build typed APIs with `@get`/`@post`, `@validate`, JWT auth, OpenAPI, and TLS.
- [FFI and Interop](guides/ffi-and-interop.md) — Export shared C ABI libraries (`prpl build --shared`) with checked buffer views.
- [Packages and Dependencies](guides/packages-and-deps.md) — Manage `pkg.toml`, `prpl.lock`, registries, and capability attenuation.
- [Post-Quantum Crypto and CNSA 2.0](guides/pqc-and-cnsa2.md) — Adopt ML-KEM-1024, ML-DSA-87, hybrid TLS 1.3, and CycloneDX CBOMs.
- [Tool Safety Manual](guides/safety-manual.md) — Build MISRA-oriented C11 output and qualification receipts for safety targets.
- [Taskfile Runner](guides/taskfile-runner.md) — Run hermetic cached builds with `prpl-task`.
- [Observability and OpenTelemetry](guides/observability-otel.md) — Instrument services with `@span` and native OTel traces.
- [Hypergraph Policy Engine](guides/policy-engine.md) — Author custom HQL, vector, call-chain, and PRPL policy packs.
- [Packaging and Installation](guides/packaging-install.md) — Install via Homebrew, Scoop, Winget, Snap, Nix, or AUR.

## 3. Reference and Manual (Information-Oriented)

Look up exact syntax, CLI flags, diagnostics, and standard library APIs.

- [Language Syntax Reference](PRPL-Syntax.md) — Complete grammar, operators, types, and expressions.
- [CLI Reference](guides/cli-reference.md) — Every `prpl` subcommand, flag, and exit code.
- [Diagnostics Reference](guides/diagnostics.md) — Error (`E0xx`), warning (`W0xx`), and runtime fault (`F0xx`) codes.
- [Standard Library Index](std/index.md) — Browse all `std/*` modules and target support tables.
- [Standard Library Reference](guides/stdlib-reference.md) — Typed signatures, capabilities, errors, and runnable examples.
- [Package Manifest (`pkg.toml`)](guides/config-manifest.md) — Schema reference for packages, memory policies, and capabilities.
- [Types and Conversions](guides/types-and-conversions.md) — Refinement ranges, decimals, units, and explicit casts.
- [Security Threat Model](../security/THREAT_MODEL.md) — STRIDE threats, trust boundaries, and mapped stoppable policy controls.
- [AI Agent Index (`llms.txt`)](llms.txt) — Compact skill and syntax index for coding agents (`prpl mcp`).

## 4. Explanation (Understanding-Oriented)

Read the architecture, proofs, and design decisions behind PRPL.

- [Language Design](DESIGN.md) — Why PRPL co-designs syntax, safety levels, and tooling for humans and AI agents.
- [Compiler Internals](internals/index.md) — Frontend CST, typed SSA PIR, C11 runtime, and SMT verification.
- [Hypergraph Architecture](guides/hypergraph-architecture.md) — How SQLite hypergraph indexing powers incremental builds and gates.
- [Memory and Cluster](guides/memory-and-cluster.md) — Zero-GC tree and slab arenas, `Ring`, `Board`, and distributed stages.
- [Concurrency Models](guides/concurrency-models.md) — Structured `cap` loops, async fibers, and deterministic ordering.
- [Design Patterns](guides/design-patterns.md) — Idiomatic error handling, pipelines, and capability boundaries.
- [Production Readiness](guides/production-readiness.md) — Hardening, supply-chain gates, and release qualification criteria.
- [Policy Engine Architecture](research/policy-engine-architecture.md) — Formal lattice proofs, four-tier packs, and evaluator isolation design.
- [HyperVec Research Paper](research/hypergraph-vectors/PAPER.md) — Formal theorems and benchmarks for hypergraph vector indexing.
