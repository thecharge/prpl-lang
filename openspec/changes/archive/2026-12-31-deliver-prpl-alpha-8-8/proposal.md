# Proposal: Deliver PRPL v1.0.0-alpha.8.8 (Adversarial Audit & Memory/Graph/Wide-Int Hardening)

## Why
Two independent adversarial red-team audits of `v1.0.0-alpha.8.7` (`PRPL-alpha-8.7-reproduction-kit.zip` and `PRPL-8.7-bug-repros.zip`) verified that the alpha.8.6 regressions, 512-bit arithmetic oracle (80/80 across VM/C11/LLVM), bounded streaming/map workloads, vector DB oracle (16/16), 8 Z3 SMT proofs, and 7/7 Unicorn MCU runs pass, while uncovering **23 concrete defects** across four surfaces:
1. **False-green assurance paths (P0):** silent 2,000-function clone cutoff (`H1`), `prpl-task` hypergraph cache ignoring declared `env:` (`T1`), and release gates omitting verifier scripts + silent missing-path skips in `graph closure` (`T2`).
2. **Memory & codegen defects (P1):** list copy-per-round beside `mem.limit` (`push_beside_limit`), `yield` loop retaining callee scratch (`yield_keeps_scratch`), ~230 B/round leak per `mem.limit` (`limit_leaks`), record-list pass-through leak (`record_list_calls`), `--simd avx512`/`avx2` missing target feature flags for `dot_i8` (`simd_dot`), cross-file private constant `E014` collision (`file_constants`), and slow 256-bit bit-mask operations (316 ns).
3. **Wide integer, graph & task-runner correctness (P1/P2):** rejected >64-bit integer literals (`L1`) and wide `text as u512`, wrong `0..63` shift diagnostic on C11/LLVM (`L2`), mutable `graph_snapshots` (`H3a`), `NaN` / unknown-subject silent success (`H3b`), `fuzz-targets` ranking `risk=0` first, `triage` short-function false twins, incomplete polyglot root/C-oneliner indexing & Type-2 alpha-renaming (`H2`), `prpl-task` CLI var precedence / `=` truncation / cycle prevalidation / inline-defer schema rejection (`T3`).
4. **Release & research rigor (P1/P2):** differential gate missing LLVM & using cumulative `RUSAGE_CHILDREN` delta (`T4`), and HyperVec paper v1.0.2 alignment between formulas, implementation, and 4 claim tiers (`H4`).

## What Changes
- Fix all 23 findings end-to-end across `crates/prpl-query`, `crates/prpl-cli`, `crates/prpl-syntax`, `crates/prpl-check`, `crates/prpl-opt`, `crates/prpl-backend-c11`, `crates/prpl-backend-llvm`, `crates/prpl-vm`, `examples/prpl_task`, `Taskfile.yml`, `scripts/verify_differential_and_scaling.py`, and `docs/research/hypergraph-vectors/`.
- Add standalone `.prpl` regression fixtures under `assets/prpl/` for every single counterexample from both audit kits.
- Bump `VERSION` to `1.0.0-alpha.8.8`, run full verification, and publish `v1.0.0-alpha.8.8` + Zenodo `v1.0.2`.

## Impact
- Eliminates every false-green path in `prpl graph` and `prpl-task`.
- Eliminates all 4 native/LLVM memory leaks in `mem.limit`, `yield`, and record-list calls.
- Brings 512-bit literals, SIMD `dot_i8`, cross-file constants, and 256-bit bit ops to full spec parity.
