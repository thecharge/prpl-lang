# End-to-End Five-Stage Verified Bare-Metal and Multi-Target Compiler Architecture

This design records the production compiler architecture integrated into `deliver-prpl-alpha-8` across **all five targets**: bare-metal native (C11 & LLVM IR), VM, WASM, containers, and freestanding embedded.

## Stage 1 — Contract Layer & Frontend (`prpl-syntax`, `prpl-check`, `prpl-fmt`)
- **First-class markers**: `@pure`, `@hot`, `@cold`, `@noalias`, `@align(N)`, `@const_eval`, `@verify(pre, post)` parsed into CST/AST, formatted idempotently by `prpl fmt`, checked by `prpl-check`, and preserved in `prpl-pir`.
- **Semantic linter**: typed-IR diagnostics for impure calls in `@pure`, discarded fallible results (`T7.7`), crossed argument names (`T7.6`), alignment/false-sharing hazards, and unbounded allocations in loops.
- **SIMD Lexer + SoA Flat-Arena AST + ART Interner**:
  - `crates/prpl-syntax/src/simd_lex.rs`: 64-byte chunk structural bitmask scanner (AVX2/SSE2/NEON + portable fallback).
  - `crates/prpl-syntax/src/art.rs`: Adaptive Radix Tree (`Node4`/`Node16` with SSE2 16-way lookup/`Node48`/`Node256`) interning identifiers to 32-bit `SymId`.
  - `crates/prpl-syntax/src/arena.rs`: Contiguous SoA `AstArena` with 32-bit `NodeId` handles.

## Stage 2 — Unified PIR Facts, Memory Layouts & Polyhedral Loop Optimizer (`prpl-pir`, `prpl-opt`, `prpl-vm`, `prpl-backend-c11`)
- **Unified PIR Fact Catalog (`R25`, `R31`, `C13`)**: SCC fixed-point inference of purity, aliasing, exclusive ownership, read-only borrow, value ranges, and last-use points.
- **Multi-target memory layouts (`R17`, `R22`, `R23`, `R28`, `R33`, `R9`, `MIS8`)**:
  - Range-sized compact lists (`u8`/`i8`/`i16`/`i32`/`i64`/`f64`/`bool`).
  - Columnar/flat-slot record lists (`1M 3-field < 10 MB`).
  - Inline short text (SSO) preserving zero bytes, UTF-8, and hashes (`1M < 25 MB`).
  - Last-use in-place buffer reuse in `map` and unified byte accounting across VM, native, WASM, containers, and embedded.
- **Polyhedral Loop Optimizer (`crates/prpl-opt/src/polyhedral.rs`)**:
  - Affine loop nest extraction (`for i in 0..N`), dependence legality verification, $T \times T$ L1 cache tiling ($T = 32$), loop interchange for unit-stride inner loops, and SIMD vectorization lowering (`R34`).

## Stage 3 — E-Graph Equality Saturation, Real `prpl-opt` Passes & CEGIS Superoptimizer (`prpl-opt`, `prpl-backend-smt`)
- **Real `prpl-opt` passes**: CSE (`R26`), LICM (`R27`), general inlining, `@const_eval` folding, bounds/overflow check elimination (`R35`), and stack promotion.
- **E-Graph Equality Saturation (`crates/prpl-opt/src/egraph.rs`)**: content-addressed hash-consed e-graph with algebraic, strength-reduction, bitwise, and branchless rewrite rules + cost-model extraction.
- **CEGIS SMT Superoptimizer (`crates/prpl-backend-smt/src/superopt.rs`)**: Rust + Z3 `Optimize` CEGIS loop synthesizing and proving minimum-cycle branchless sequences (`abs`, `min`, `max`, `clamp`, bit-ops) for `@hot @pure` scalar functions over all $2^{64}$ inputs.

## Stage 4 — Multi-Target Unboxed Codegen, Translation Validation & Contract Proofs (`prpl-backend-c11`, `prpl-backend-llvm`, `prpl-backend-smt`, `prpl-vm`)
- **Unboxed native codegen**: extend `unboxed.rs` & C11/LLVM lowering to emit raw native types for typed functions, `mut` params, read-only borrows (zero `pv_share`/`pv_clone`), flat structs, `@cold` sections, `@align(N)`, and `@noalias` `restrict` across bare-metal native, WASM, container, and embedded targets.
- **Direct LLVM IR emission**: `crates/prpl-backend-llvm/src/ir_emit.rs` emitting typed LLVM IR (`noalias`, `nsw`, `align`, `hot`/`cold`) compiled directly via `clang`/LLVM for native, WASM, and embedded targets.
- **Alive2-style Translation Validation (`crates/prpl-backend-smt/src/validate.rs`)**: verifies `(Before_PIR, After_PIR)` semantic refinement via Z3.
- **`@verify(pre, post)` Contract Proofs**: lowered directly into `prpl-backend-smt` Hoare verification conditions.

## Stage 5 — Differential Fuzzing, IR Chaos & Qualification (`prpl-test`, `tests/hooks/`)
- **Grammar-aware differential fuzzer** (`crates/prpl-test/src/fuzz.rs`, `tests/hooks/test_diff_fuzz.py`): generates random UB-free PRPL programs and verifies identical results across VM (`-O0`), native (`--optimize`), WASM, and embedded/container builds, with automatic delta reduction.
- **IR Chaos Injection**: pass-order shuffling in `prpl-opt` and OOM/fault injection.
