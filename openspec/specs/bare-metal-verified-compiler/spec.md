# Specification: Bare Metal Verified Compiler

## Purpose

Define the bare metal verified compiler requirements for PRPL.

## Requirements

### Requirement: First-class compiler markers and semantic linting
The compiler frontend SHALL parse, format, type-check, and lower first-class compiler markers (`@pure`, `@hot`, `@cold`, `@noalias`, `@align(N)`, `@const_eval`, and `@verify(pre, post)`) across native bare-metal, GPU (CUDA, HIP, Vulkan, WebGPU), VM, WASM, container, and embedded targets.
The semantic linter SHALL run on typed IR and diagnose purity violations, discarded fallible results, unambiguous crossed argument names, alignment hazards, and unbounded loop allocations.

#### Scenario: Reject an impure call inside a pure function
- **WHEN** a function marked `@pure` performs I/O, mutates global state, or calls an impure function
- **THEN** type checking fails with a diagnostic naming the impure callee and marker
- **AND** removing the impure call restores compilation on all targets

#### Scenario: Format and preserve all compiler markers
- **WHEN** `prpl fmt` formats a module containing `@pure`, `@hot`, `@cold`, `@noalias`, `@align(64)`, `@const_eval`, and `@verify(pre, post)`
- **THEN** formatting is idempotent and preserves every marker and argument verbatim

#### Scenario: Enforce compile-time constant evaluation
- **WHEN** an expression or function marked `@const_eval` depends only on compile-time constants
- **THEN** the compiler folds it to a constant before target lowering with zero runtime cost
- **AND** a `@const_eval` expression that reads runtime state fails checking deterministically

### Requirement: SIMD lexing, flat-arena SoA AST, and ART identifier interning
The frontend SHALL provide a 64-byte chunk SIMD structural scanner (with AVX2/SSE2/NEON and portable scalar fallback), a contiguous Structure-of-Arrays (SoA) AST arena using 32-bit `NodeId` and `SymId` handles, and an Adaptive Radix Tree (ART) interner with SIMD 16-way node lookup.

#### Scenario: Preserve exact lexical and AST parity
- **WHEN** a PRPL source file is scanned by the SIMD structural scanner and interned through the ART into the SoA AST arena
- **THEN** token streams, spans, and symbol identities match the reference lexer byte for byte across ASCII, UTF-8, escaped strings, and comments

### Requirement: Unified PIR fact, ownership, memory layout, and polyhedral loop optimization
The mid-end SHALL compute a unified PIR fact catalog covering purity, exclusive ownership, read-only borrows, value ranges, and last-use sites across SCCs (`R25`, `R31`, `C13`).
The runtime and code generator SHALL apply compact range-sized list storage (`R17`), columnar/flat record layouts (`R22`), inline short text (`R23`), and last-use buffer reuse (`R28`, `R33`) with unified byte accounting (`R9`, `MIS8`) across native, VM, WASM, container, and embedded targets.
The polyhedral loop optimizer SHALL detect affine loop nests, verify dependence legality, and apply L1 cache tiling and loop interchange for unit-stride SIMD vectorization (`R34`).

#### Scenario: Eliminate redundant sharing on read-only borrows
- **WHEN** a function reads a list or record parameter without mutating or escaping it
- **THEN** the compiler proves read-only borrow in PIR and omits runtime `pv_share` and `pv_clone` across native, VM, WASM, and embedded targets

#### Scenario: Tile and interchange an affine matrix multiply loop nest
- **WHEN** a 3-deep affine loop nest computes matrix multiplication under `--optimize`
- **THEN** the polyhedral pass tiles the loop nest for L1 cache locality and interchanges the inner loops to unit stride
- **AND** outputs match the unoptimized VM reference bit for bit

### Requirement: E-graph equality saturation, real PIR passes, and CEGIS superoptimization
The optimizer (`prpl-opt`) SHALL execute real IR transformations including pure-call CSE (`R26`), loop-invariant code motion (`R27`), general inlining, bounds/overflow check elimination (`R35`), and E-graph equality saturation with cost-model extraction.
For `@hot` pure scalar functions under `--optimize`, the compiler SHALL invoke an SMT-backed CEGIS superoptimizer (Z3 `Optimize`) that synthesizes and proves bit-for-bit equivalent branchless sequences across all inputs.

#### Scenario: Saturate and extract optimal arithmetic expressions
- **WHEN** a function contains algebraically redundant or phase-order-sensitive integer/bitwise expressions
- **THEN** E-graph saturation discovers the minimum-cost equivalent expression regardless of pass order
- **AND** VM, native, WASM, and embedded outputs remain identical

#### Scenario: Synthesize and prove branchless bare-metal sequences for hot functions
- **WHEN** a `@hot @pure` scalar function such as `abs_i64` or `min_i64` is compiled with `--optimize`
- **THEN** the CEGIS superoptimizer synthesizes a branchless instruction sequence and Z3 proves equivalence over all 64-bit inputs (including `INT64_MIN` overflow edges)

### Requirement: Multi-target unboxed lowering, translation validation, and contract proofs
The compiler SHALL lower statically typed functions, `mut` parameters, read-only borrows, flat structs, and typed slices without `prpl_val_t` boxing across native C11, LLVM IR, GPU (PTX/HIP/SPIR-V/WGSL), WASM, container, and embedded targets, honoring `@cold` section placement, `@align(N)`, and `@noalias`.
The SMT backend SHALL provide Alive2-style translation validation verifying `(Before_PIR, After_PIR)` refinement for optimizer passes and discharge `@verify(pre, post)` Hoare obligations via Z3.

#### Scenario: Reject a broken optimization via translation validation
- **WHEN** an optimization pass introduces signed overflow or alters a defined output on any input
- **THEN** Alive2-style SMT translation validation returns a concrete counterexample and rejects the transformation

#### Scenario: Discharge and refute verify contracts
- **WHEN** a function carries `@verify(pre, post)` with a valid postcondition
- **THEN** Z3 proves the obligation at compile time; when the postcondition is violated, compilation fails with the exact counterexample input

### Requirement: Grammar-aware differential fuzzing and IR chaos testing
The verification suite SHALL include a grammar-aware differential fuzzer comparing unoptimized VM (`-O0`), optimized native (`--optimize`), WASM, and embedded/container targets, with automatic delta reduction on any divergence.
The optimizer SHALL support pass-order shuffling and fault/OOM chaos injection to expose phase-ordering and recovery defects.

#### Scenario: Match outputs across targets and random pass orders
- **WHEN** the differential fuzzer generates random UB-free PRPL programs and runs them across VM, optimized native, WASM, and shuffled pass orders
- **THEN** all targets agree on stdout, exit status, and fault codes with zero divergences
