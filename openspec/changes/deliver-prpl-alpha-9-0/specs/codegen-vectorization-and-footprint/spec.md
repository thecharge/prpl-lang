## ADDED Requirements

### Requirement: Symbolic-index bounds elimination and auto-vectorization fast paths
`crates/prpl-backend-c11` (`unboxed/bounds.rs`, `units.rs`, `cross.rs`) and `crates/prpl-backend-llvm` SHALL eliminate redundant overflow and bounds checks on provably in-bounds symbolic linear indexing (`a[row_i + k]` with loop-invariant `row_i` and bounded `k`), preserve `-O3` optimization on the entry unit when sharded units exist, and provide an explicit opt-in contracted-FMA flag (`--fp-contract=fast` / default-safe strict IEEE when unspecified) so ARMv8 NEON and x86-64 AVX2 inner loops vectorize cleanly without altering strict-IEEE semantics by default.

#### Scenario: Matrix inner loop auto-vectorizes with zero per-element bounds calls
- **WHEN** a PRPL matrix multiplication kernel with `a[row_i + k]` is compiled with `--optimize`
- **THEN** the emitted C11/LLVM IR hoists bounds verification outside the inner loop, emits direct contiguous pointer loads without `prpl_add_i64` / `prpl_uvec_f64_at` inside the inner loop, and preserves `-O3` on sharded entry units

### Requirement: Hardware-accelerated SHA-256, unboxed 32-bit storage, and stripped release footprint
`crates/prpl-backend-c11` (`c_src/std_crypto.c`, `unboxed.rs`, `c_src/std_data.c`, `c_src/std_decimal.c`) and release packaging scripts SHALL:
- Enable ARMv8 `__ARM_FEATURE_SHA2` (and x86-64 SHA-NI when available) hardware SHA-256 acceleration in `std_crypto.c` with constant-time scalar fallback and bit-exact NIST KAT parity.
- Support unboxed 32-bit integer vectors (`list<u32>` / `list<i32>`) in `unboxed.rs` to halve cache footprint on 32-bit integer workloads.
- Reduce per-record boxing overhead in `std_data.c` (`std/json`) and string round-tripping in `std_decimal.c` via fast-path unboxed/binary representations while preserving exact semantic parity.
- Strip debug symbols from published release `prpl` binaries (with optional separate debuginfo) to cut dev-container disk footprint significantly below the 70 MB unstripped size.

#### Scenario: ARMv8 SHA-256 hardware path matches scalar KATs bit-for-bit
- **WHEN** `std/crypto` SHA-256 executes on an ARMv8 host with `__ARM_FEATURE_SHA2`
- **THEN** all NIST KAT digests match the scalar implementation bit-for-bit while measurably reducing `digest` benchmark latency
