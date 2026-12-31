## ADDED Requirements

### Requirement: Unified typed buffer/view, ownership, region, and effect PIR (`P1–P3`, `SYS-PIR-02`, `SYS-OWN-04`)
`crates/prpl-pir/src/array.rs` and `crates/prpl-check/` SHALL unify ordinary arrays and explicit shaped arrays onto one canonical typed view and effect SSA substrate carrying element dtype (`I8`/`U32`/`I32`/`F32`/`I64`), extent, stride, alignment, inferred ownership/lease/pin provenance (`SYS-OWN-04`), region/destination-passing output buffers, and strict byte/credit quotas without requiring manual pointer plumbing in ordinary PRPL code.

#### Scenario: Ordinary and shaped array pipelines share one typed view PIR
- **WHEN** the compiler lowers both ordinary array operations and shaped array kernels through `crates/prpl-pir/src/array.rs`
- **THEN** both populate canonical typed view/layout/ownership/region nodes and enforce bounds, aliasing, and quota contracts fail-closed

### Requirement: Semantic `StreamPlan` fusion, exact numerical kernel algebra, and certificate-bound PCO (`P4`, `P5`, `P10`, `SYS-FUSE-03`)
`crates/prpl-opt/` SHALL lower pipelines through a semantic `StreamPlan` preserving evaluation order, checked overflow, and stable filter sequence semantics with fail-closed fallback (`SYS-FUSE-03`), enforce exact integer/VNNI kernel algebra while forbidding silent IEEE-754 floating-point reassociation, and gate all bounds-elision, fusion, storage-reuse, and vectorization rewrites behind PCO certificates plus a calibrated cost model emitting per-function receipts.

#### Scenario: FP reassociation is rejected and uncertified rewrites fail closed
- **WHEN** `prpl-opt` optimizes floating-point reductions or encounters a missing/invalid PCO certificate
- **THEN** IEEE-754 evaluation order is preserved (never silently reassociated) and uncertified rewrites fall back cleanly while emitting an optimization receipt

### Requirement: Portable GPU `KernelPlan`, widened 2D `u32` dispatch bounds, and `--gpu-format` alignment (`P6`, `SYS-GPU-05`, `SYS-GPU-06`, `SYS-PORT-08`)
`crates/prpl-backend-gpu/` and `crates/prpl-cli/` SHALL enforce an explicit dtype/profile support matrix (failing closed on unsupported profiles such as WGSL `i64` with zero silent narrowing), widen host dispatch grid bounds with lane certificates to prevent `u32` flattened-index wraparound (`SYS-GPU-06`), and align `--gpu-format` CLI parsing and documentation (`spirv`, `ptx`, `wgsl`, `hip` / `rocm` discrepancy resolved, `SYS-GPU-05`).

#### Scenario: Oversized GPU dispatch grid and unsupported WGSL `i64` fail closed
- **WHEN** a host dispatch exceeds widened `u32` grid bounds or a WGSL target receives an `i64` kernel
- **THEN** the compiler/dispatcher rejects the invalid configuration fail-closed with an explicit diagnostic and never silently wraps or narrows

### Requirement: Durable I/O substrate, typed incremental validator PIR, and general typed foreign ABI (`P7`, `P8`, `P9`, `SYS-ABI-01`)
PRPL SHALL enforce bounded framing/body-admission quotas, tenant isolation guards, durable fsync/group-commit ordering, and crash-prefix recovery (`P7`), lower service-boundary validators into bounded-allocation incremental typed PIR (`P8`), and ship a general versioned typed foreign ABI (`prpl_view`/`prpl_status`, `P9`, `SYS-ABI-01`) supporting checked borrow-only `I8`/`U32`/`F32`/`I64` multi-buffer views, caller-provided outputs, scalar returns, and alignment/stride/ownership/epoch validation.

#### Scenario: Invalid foreign view layout or framing quota overflow is rejected before uncharged allocation
- **WHEN** a foreign caller passes a misaligned, overlapping, or out-of-bounds `prpl_view` or a service receives a frame exceeding its declared byte quota
- **THEN** the runtime returns an explicit `prpl_status` error code before performing any uncharged heap allocation or unsafe memory access

### Requirement: 55-obligation Z3 SMT systems primitives suite and MCU preset qualification (`SYS-MCU-09`, Gates A–G)
`formal/smt/systems_primitives/` and `scripts/verify_formal.sh` SHALL include and verify all 55 Z3 SMT-LIB2 obligations (`51 UNSAT` invariants + `4` deliberate `SAT` counterexamples: `C08-overflow-counterexample`, `D11-gpu-grid-wrap-counterexample`, `E10-hash-collision-counterexample`, `F04-fp-no-reassociate`) across `view`, `ownership`, `region`, `fusion`, `numeric`, `gpu`, `io`, `abi`, `layout`, and `work`, failing closed on any verdict mismatch, and SHALL qualify documented MCU board presets with explicit static-memory and capability policies (`SYS-MCU-09`).

#### Scenario: Z3 suite validates 51 UNSAT invariants and 4 deliberate SAT counterexamples
- **WHEN** `scripts/verify_formal.sh` executes the 55-obligation systems primitives manifest
- **THEN** all 51 safety/algebraic obligations return `unsat` and all 4 counterexamples return `sat`, failing closed if any solver verdict flips
