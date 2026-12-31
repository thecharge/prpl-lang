# Design: PRPL v1.0.0-alpha.8.8 Hardening Architecture

## 1. Fail-Closed Hypergraph & Task Cache (P0)
- **Exact clone search (`H1`):** Replace the `LIMIT 2000` lexical prefix and `limit * 4` early exit in `crates/prpl-query/src/sqlite_store/vectors.rs` (`query_type3_clones`) with a full streaming scan over all indexed function vectors maintaining a bounded min-heap of size `limit`, plus a minimum token/line threshold for triage (`triage` false-twin filter) and explicit `scanned_functions`, `total_functions`, `truncated` fields in the JSON response.
- **Complete `prpl-task` hypergraph cache key (`T1`):** Include canonicalized `env_map` entries and `Taskfile.yml` content hash in `examples/prpl_task/cache.prpl` for `method: hypergraph`, matching `checksum` mode.
- **Fail-closed closures (`T2`):** Make `SqliteHyperGraph::paths_closure_digest` return an error if any declared source path does not exist, and include verifier scripts (`scripts/verify_*.sh`, `scripts/*.py`, `tooling/standards/*`) in every `Taskfile.yml` gate's `sources:`.

## 2. Memory, SIMD, Constants & Wide Integers
- **`mem.limit` & loop scratch leaks (`push_beside_limit`, `yield_keeps_scratch`, `limit_leaks`, `record_list_calls`):**
  - `limit_leaks`: free/reclaim the temporary sub-arena slab/header on `mem.limit` exit instead of leaking ~230 B per call.
  - `push_beside_limit`: avoid forcing deep COW copy of outer carried lists on every `mem.limit` iteration when the list is mutated in-place outside the `mem.limit` boundary.
  - `yield_keeps_scratch`: run per-iteration scratch arena rewind inside `for ... { yield callee(...) }` after promoting only the yielded element into the result vector.
  - `record_list_calls`: pass immutable `Record[]` slices by borrowed view/const pointer without cloning or allocating per call.
- **SIMD `dot_i8` (`simd_dot`):** Pass `-mavx512vnni` (for `--simd avx512`) and `-mavx2` (for `--simd avx2`) to the C11/LLVM clang driver when emitting SIMD intrinsics, or gate `_mm512_dpbusd_epi32` cleanly on `__AVX512VNNI__`.
- **Cross-file private constants (`file_constants`):** Scope non-exported top-level `let` constants to their defining file/module so two files in the same package can both define private `let SIZE: int = 4` without colliding on `E014`.
- **512-bit literals & diagnostics (`L1`, `L2`, 256-bit bit ops):** Parse arbitrary-width unsigned/signed decimal/hex/binary integer literals up to 512 bits in `prpl-syntax` + `prpl-check`, lower to unboxed limbs in VM/C11/LLVM, support wide `text as u512`, emit width-specific shift range diagnostics (`0..511`), and unbox 256-bit bitwise ops cleanly so mask checks run in single-digit nanoseconds.

## 3. HyperVec Graph Integrity, `prpl-task` Dialect, Differential Gate & Paper v1.0.2
- **Immutable snapshots & finite CLI (`H3a`, `H3b`, `impact`):** Reject duplicate snapshot IDs unless `--force` is passed; reject `NaN`/`Inf`/out-of-range `--alpha`/`--min-sim`; return nonzero error when `graph impact <target>` or `graph closure crate:<name>` references an unknown node/crate.
- **`fuzz-targets` & `triage` ranking:** Weight diffused `risk` primarily in `rank_fuzz_targets` so `risk == 0.0` never outranks nonzero-risk targets; enforce minimum structural size in `triage` clone pairs to eliminate short-function false twins.
- **Polyglot indexing & Type-2 alpha-renaming (`H2`):** Allow `src/` and root `.prpl`/`.py`/`.c`/`.rs` files in `repo_index/walker.rs`; parse single-line C functions; preserve first-occurrence variable IDs in `body_t2_hash` so `a + a` ≠ `a + b`.
- **`prpl-task` CLI & DAG (`T3a`, `T3b`):** Apply CLI `KEY=val` overrides AFTER YAML root/task vars, split only on first `=`, detect DAG cycles before execution with full cycle path, and reject unsupported `cmds:` map forms.
- **Differential gate (`T4`) & Paper `v1.0.2` (`H4`):** Test VM + C11 + LLVM in `scripts/verify_differential_and_scaling.py` with isolated per-process peak RSS (`wait4` / `/usr/bin/time -v`), and update `docs/research/hypergraph-vectors/PAPER.md` to `v1.0.2` matching exact implemented formulas and 4 claim tiers.
