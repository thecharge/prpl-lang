# Requirement index for the beta benchmark

[Decision](beta-readiness.md) · [Benchmark workload IDs](beta-benchmark.md#workload-matrix) · [Measured evidence](verification.md)

This index maps 16 change requirements and 56 existing requirements to a primary workload.
It records scope only. An entry conveys no pass or readiness status.
The [scenario index](scenarios.csv) assigns specific [suite cases](acceptance-suite.md) to all 114 scenarios and seven requirements without scenarios.
Follow each source link for its scenarios and combine the primary workload with the relevant cross-cutting checks.
Complete capability work during alpha. Repeat the matrix for beta polish.

## Change requirements

| Workload | Source | Requirement |
| --- | --- | --- |
| B17 | [backend-facade-and-targets L3](../specs/backend-facade-and-targets/spec.md#L3) | Conditional C11 static linking for TLS and SQLite without bloating pure binaries |
| B13 | [backend-facade-and-targets L10](../specs/backend-facade-and-targets/spec.md#L10) | C11 `#line` source-map emission for DWARF debugging |
| B22 | [external-validation-studies L3](../specs/external-validation-studies/spec.md#L3) | Pinned 1B-model 50-task constrained-decoding benchmark (`B-PER-2`) |
| B22 | [external-validation-studies L10](../specs/external-validation-studies/spec.md#L10) | 5-learner 15-minute and 2-hour usability study (`B-PER-1`) |
| B18 | [hardware-hil-validation L3](../specs/hardware-hil-validation/spec.md#L3) | Hardware-in-the-loop MCU flashing and verification harness |
| B19 | [hardware-hil-validation L14](../specs/hardware-hil-validation/spec.md#L14) | Live GPU runtime execution and CPU-oracle numerical parity |
| B15 | [http-and-tls L3](../specs/http-and-tls/spec.md#L3) | Real outbound HTTP/1.1 and HTTPS/TLS client in `std/http` |
| B15 | [http-and-tls L18](../specs/http-and-tls/spec.md#L18) | Optional TLS termination in `http.serve` |
| B17 | [multi-platform-releases L3](../specs/multi-platform-releases/spec.md#L3) | Multi-OS and multi-arch reproducible release matrix |
| B17 | [multi-platform-releases L16](../specs/multi-platform-releases/spec.md#L16) | OS-aware `install.sh` and PowerShell `install.ps1` |
| B13 | [native-dap-and-registry L3](../specs/native-dap-and-registry/spec.md#L3) | C11 `#line` source mapping and native DWARF debugging in `prpl dap` |
| B12 | [native-dap-and-registry L10](../specs/native-dap-and-registry/spec.md#L10) | Signed static git-backed package index under `sndv.xyz` |
| B03 | [package-and-toolchain-ecosystem L3](../specs/package-and-toolchain-ecosystem/spec.md#L3) | Beta `std/http` TLS and `std/db` live SQL drivers in standard library |
| B12 | [package-and-toolchain-ecosystem L10](../specs/package-and-toolchain-ecosystem/spec.md#L10) | Static `sndv.xyz` registry resolution in `prpl-pkg` |
| B16 | [sql-database-drivers L3](../specs/sql-database-drivers/spec.md#L3) | Embedded zero-dependency SQLite driver in `std/db` |
| B16 | [sql-database-drivers L14](../specs/sql-database-drivers/spec.md#L14) | Live PostgreSQL wire-protocol driver in `std/db` |

## Existing requirements

| Workload | Source | Requirement |
| --- | --- | --- |
| B12 | [alpha-production-readiness L5](../../../specs/alpha-production-readiness/spec.md#L5) | Private Repositories, Enterprise Registries, and Safe Secrets / Env Design |
| B12 | [alpha-production-readiness L20](../../../specs/alpha-production-readiness/spec.md#L20) | Unified Package Reviewer (`prpl audit`) & Production Multi-Package Example |
| B11 | [alpha-production-readiness L25](../../../specs/alpha-production-readiness/spec.md#L25) | Built-In Zero-CI Spell Checker (`prpl spell` + LSP) with Word Lists and Exclusions |
| B17 | [alpha-production-readiness L32](../../../specs/alpha-production-readiness/spec.md#L32) | `1.0.0-alpha.1` Versioning, Attribution, and `std/meta` |
| B03 | [alpha-production-readiness L37](../../../specs/alpha-production-readiness/spec.md#L37) | Modular Design Patterns, Sandboxed Custom `@decorator`, and Override Governance |
| B05 | [alpha-production-readiness L44](../../../specs/alpha-production-readiness/spec.md#L44) | Cross-OS Interop, SIMD Acceleration, and 5-Domain Compliance |
| B04 | [alpha-production-readiness L51](../../../specs/alpha-production-readiness/spec.md#L51) | Unison-Style Content-Addressed Incremental Compilation, JIT/REPL, Sound Refinements, and Zero Leaks |
| B21 | [alpha-production-readiness L59](../../../specs/alpha-production-readiness/spec.md#L59) | `prpl-grep` (`rungrep`) 1:1 `ripgrep` Clone, Benchmarks, Complete Docs, Demos, and Alpha Release |
| B05 | [backend-facade-and-targets L5](../../../specs/backend-facade-and-targets/spec.md#L5) | Capability-advertising compiler backend facade |
| B05 | [backend-facade-and-targets L12](../../../specs/backend-facade-and-targets/spec.md#L12) | VM-oracle byte-for-byte differential equivalence gate |
| B18 | [backend-facade-and-targets L19](../../../specs/backend-facade-and-targets/spec.md#L19) | Portable C11 native and embedded backend adapter |
| B05 | [backend-facade-and-targets L30](../../../specs/backend-facade-and-targets/spec.md#L30) | Cranelift Tier-1 JIT, REPL, and LLVM Tier-2 optimizer and WASM adapters |
| B19 | [backend-facade-and-targets L41](../../../specs/backend-facade-and-targets/spec.md#L41) | GPU kernel compilation adapter |
| B10 | [backend-facade-and-targets L48](../../../specs/backend-facade-and-targets/spec.md#L48) | Multi-solver SMT-LIB2 prover backend |
| B17 | [backend-facade-and-targets L55](../../../specs/backend-facade-and-targets/spec.md#L55) | Bit-for-bit reproducible builds |
| B05 | [backend-facade-and-targets L63](../../../specs/backend-facade-and-targets/spec.md#L63) | Zero silent miscompilation and hardened Embedded, WASM, GPU, and Cranelift target contracts |
| B01 | [compiler-frontend-and-pir L5](../../../specs/compiler-frontend-and-pir/spec.md#L5) | Canonical lexical and syntactic compliance with prpl.gbnf |
| B02 | [compiler-frontend-and-pir L20](../../../specs/compiler-frontend-and-pir/spec.md#L20) | Progressive three-level feature gating and diagnostic isolation |
| B02 | [compiler-frontend-and-pir L27](../../../specs/compiler-frontend-and-pir/spec.md#L27) | Complete static type, unit, shape, and narrowing analysis |
| B03 | [compiler-frontend-and-pir L42](../../../specs/compiler-frontend-and-pir/spec.md#L42) | Compile-time taint, security, capability, and compliance gates |
| B08 | [compiler-frontend-and-pir L53](../../../specs/compiler-frontend-and-pir/spec.md#L53) | Concurrency, memory-boundary, and loop-allocation static safety |
| B04 | [compiler-frontend-and-pir L64](../../../specs/compiler-frontend-and-pir/spec.md#L64) | Compile-time decorator expansion, monomorphization, and typed PIR lowering |
| B02 | [compiler-frontend-and-pir L75](../../../specs/compiler-frontend-and-pir/spec.md#L75) | Order-independent overload resolution, canonical record layouts, and recursive/union/closure PIR ABI |
| B01 | [compiler-frontend-and-pir L100](../../../specs/compiler-frontend-and-pir/spec.md#L100) | Unified range/slice syntax, raw backtick strings, iterable/streamable text, Level 1 enums, and typed mem.limit blocks |
| B07 | [memory-and-execution-runtime L5](../../../specs/memory-and-execution-runtime/spec.md#L5) | Three-tier zero-GC region and scope memory runtime |
| B07 | [memory-and-execution-runtime L16](../../../specs/memory-and-execution-runtime/spec.md#L16) | Tree, slab, and auto backends with SIMD-probed control bytes and CLOCK spill |
| B07 | [memory-and-execution-runtime L27](../../../specs/memory-and-execution-runtime/spec.md#L27) | Runtime enforcement of per-package memory policies, isolation, and accounting |
| B07 | [memory-and-execution-runtime L38](../../../specs/memory-and-execution-runtime/spec.md#L38) | Zero-storage mode, memory boundaries, ring queues, and typed blackboards |
| B08 | [memory-and-execution-runtime L49](../../../specs/memory-and-execution-runtime/spec.md#L49) | Stackless coroutine trampoline and deterministic structured scheduler |
| B05 | [memory-and-execution-runtime L60](../../../specs/memory-and-execution-runtime/spec.md#L60) | Portable bit-identical floating-point math and guarded Sync recursion |
| B17 | [memory-and-execution-runtime L71](../../../specs/memory-and-execution-runtime/spec.md#L71) | OS-level capability sandboxing and rootless container enforcement |
| B09 | [memory-and-execution-runtime L78](../../../specs/memory-and-execution-runtime/spec.md#L78) | Built-in hardware-speed OpenTelemetry observability |
| B09 | [memory-and-execution-runtime L92](../../../specs/memory-and-execution-runtime/spec.md#L92) | Distributed cluster stages, transport selection, and task checkpoint/migration |
| B07 | [memory-and-execution-runtime L100](../../../specs/memory-and-execution-runtime/spec.md#L100) | Linked C11 runtime with O(1) scoped arena reclamation, streaming I/O, and zero-DOM JSON projection |
| B09 | [memory-and-execution-runtime L114](../../../specs/memory-and-execution-runtime/spec.md#L114) | End-to-end native OpenTelemetry instrumentation and real multi-container streaming `@stage` |
| B11 | [package-and-toolchain-ecosystem L5](../../../specs/package-and-toolchain-ecosystem/spec.md#L5) | Unified single-binary prpl CLI and verified multi-platform distribution |
| B06 | [package-and-toolchain-ecosystem L20](../../../specs/package-and-toolchain-ecosystem/spec.md#L20) | Complete standard library and built-ins across targets |
| B12 | [package-and-toolchain-ecosystem L31](../../../specs/package-and-toolchain-ecosystem/spec.md#L31) | Deterministic MVS package manager, workspaces, and capability inheritance |
| B12 | [package-and-toolchain-ecosystem L42](../../../specs/package-and-toolchain-ecosystem/spec.md#L42) | Rich package manifest metadata, git branch/release support, versioning, and authorship |
| B12 | [package-and-toolchain-ecosystem L59](../../../specs/package-and-toolchain-ecosystem/spec.md#L59) | Package license allowances, transitive license enforcement, and attribution export |
| B12 | [package-and-toolchain-ecosystem L70](../../../specs/package-and-toolchain-ecosystem/spec.md#L70) | Complete deterministic package locking and offline frozen builds |
| B12 | [package-and-toolchain-ecosystem L85](../../../specs/package-and-toolchain-ecosystem/spec.md#L85) | Audited per-package version freezing with mandatory reason |
| B12 | [package-and-toolchain-ecosystem L100](../../../specs/package-and-toolchain-ecosystem/spec.md#L100) | Compiler-verified automatic semantic versioning for packages and programs |
| B07 | [package-and-toolchain-ecosystem L116](../../../specs/package-and-toolchain-ecosystem/spec.md#L116) | Package-level memory approach contracts and backend compatibility handling |
| B10 | [package-and-toolchain-ecosystem L138](../../../specs/package-and-toolchain-ecosystem/spec.md#L138) | First-class PRPL testing, fuzzing, compute probes, and E2E-generated documentation |
| B20 | [package-and-toolchain-ecosystem L153](../../../specs/package-and-toolchain-ecosystem/spec.md#L153) | Complete IDE, grammar, AI-model, playground, and data-ecosystem tooling |
| B06 | [package-and-toolchain-ecosystem L179](../../../specs/package-and-toolchain-ecosystem/spec.md#L179) | Single-source stdlib/LSP/docs vocabulary, pruned synonyms, and real CLI/packaging workflows |
| B14 | [package-and-toolchain-ecosystem L189](../../../specs/package-and-toolchain-ecosystem/spec.md#L189) | Self-contained beginner-proof Docs Portal, GitHub Pages publishing, and interactive 1 GB benchmark/OTel explorer |
| B23 | [verification-testing-and-appsec-pipeline L5](../../../specs/verification-testing-and-appsec-pipeline/spec.md#L5) | Compiler and runtime coding guidelines and S-CNF-4 self-compliance |
| B10 | [verification-testing-and-appsec-pipeline L12](../../../specs/verification-testing-and-appsec-pipeline/spec.md#L12) | Multi-tier test pyramid and differential fuzzing pipeline |
| B14 | [verification-testing-and-appsec-pipeline L27](../../../specs/verification-testing-and-appsec-pipeline/spec.md#L27) | E2E-autogenerated documentation conforming to ASD-STE100 / ANSI and ISO 24495-1 Plain Language |
| B10 | [verification-testing-and-appsec-pipeline L42](../../../specs/verification-testing-and-appsec-pipeline/spec.md#L42) | Industry-standard mutation testing across compiler, runtime, IDE, and PRPL user code |
| B10 | [verification-testing-and-appsec-pipeline L53](../../../specs/verification-testing-and-appsec-pipeline/spec.md#L53) | Fast automated multi-layered formal verification pipeline |
| B03 | [verification-testing-and-appsec-pipeline L64](../../../specs/verification-testing-and-appsec-pipeline/spec.md#L64) | Application security (AppSec), sanitizers, and supply-chain hardening pipeline |
| B23 | [verification-testing-and-appsec-pipeline L76](../../../specs/verification-testing-and-appsec-pipeline/spec.md#L76) | Issue-only repository governance, GitHub Pages publishing, local git hooks, and hook self-tests |
| B21 | [verification-testing-and-appsec-pipeline L96](../../../specs/verification-testing-and-appsec-pipeline/spec.md#L96) | Enforced self-compliance gates, STRIDE security regression suite, and 1 GB ≤ 14 MB benchmark verification |
