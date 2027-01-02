## Context

PRPL `v1.0.0-alpha.8.9` underwent an independent re-review comparing 62 findings across `374da4b4` and `9fe5c553` (source reference `c1e6a48c5eb46b23b1fff1f6b4d590fbb5929c56`), recording 27 passes, 25 partial results, 9 open defects, and 1 unverified gate. Simultaneously:
- Empirical analysis of `prpl-hypergraph.sqlite` revealed that `v_calls` has 0 Rust `idx:fn_call` edges (`162,359` edges are 100% `.prpl`), `fn_struct_v1` alpha-normalizes away symbol names needed for test-to-function void detection, and `mutate_engine` executes flat test lists without formal Tier-0 equivalence pruning or Tier-1 fastest-first unit-test cascades.
- External-repo polyglot audits on `sgl-project/sglang` and `omacom/omarchy` exposed 4 ergonomic gaps in `prpl graph index` and `crates/prpl-query`: relative adapter script resolution against `--adapter-dir`, extensionless shebang sniffing for Linux `bin/` directories, missing `--help` and non-standard root discovery (`bin/`, `shell/`, `install/`, `default/`), and 5 `perf_leak_consistency` SQL views kept outside built-in `prpl-query` views.

`v1.0.0-alpha.9.0` unifies the 22-task, 18-PR Production Track (`P01`–`P22`, `USD 0` incremental spend), Hypergraph Track 2 (Sound Two-Tier Mutation Engine), and External-Repo Polyglot Indexer Ergonomics into one sealed, proof-first release architecture.

## Goals / Non-Goals

**Goals:**
- **Single-Revision Truth & Zero False Greens (`P01`–`P05`):** Bind every test, parity observation, benchmark, WASM asset, and package to one clean compiler digest (`candidate.json`); pre-resolve every test selector to concrete binaries/case IDs; flip `require_recorded_runs = true` in `tooling/standards/parity_matrix.toml`; prove warm-vs-cold `graph-affected` equivalence; enforce all `X25` latency/size budgets (`<= 0.5 ms` WAL, `<= 15 ms` schema batch, `<= 4 ms` blob vectors, `<= 30 MB` DB).
- **Full Multi-Target Semantic Execution (`P06`–`P10`):** Replace emission-only and differential-only assumptions with independent semantic/effect oracles across VM tree/slab, C11 O0/O3, LLVM, Cranelift, freestanding embedded (build-link-execute), WASI/browser/WASM-lite, and specialized GPU/FPGA/mobile/cross-target runners.
- **Sound Hypergraph + Vector Mutation Engine (Track 2 + `P12`):** Populate Rust `idx:fn_call` edges and deterministic 64-byte SQ8 `fn_ident_v1` vectors (zero ML dependencies), deploy zero-`SCAN` views (`v_tce_equiv_mutants`, `v_mutant_vector_voids`, `v_mutant_priority`), enforce Theorem 3A (100% kill-set completeness) with Tier-0 formal `mut:tce_equiv` pruning + Tier-1 fastest-first unit cascade + Tier-2 E2E survivors-only, lock `MUT-002` (zero unsound skips/waivers) alongside `MUT-001`, add `SHIFT-LEFT-003` (commit-stage vector-void hotspot warning), and clear all 5 historical policy halts (`R28`).
- **Zero-Friction External-Repo Polyglot Indexing:** Resolve relative adapter script paths against `--adapter-dir`, sniff extensionless shebangs (`bash`, `sh`, `python3`, `node`, etc.), add `prpl graph index --help` and non-standard polyglot roots (`bin/`, `shell/`, `install/`, `default/`), and promote `v_quad_loops`, `v_leak_risks`, `v_state_before_validate`, `v_nested_loop_calls`, and `v_lock_held_loops` to built-in `prpl-query` views.
- **Hardened Trust Boundaries, Perf Recovery, Reproducible Packaging & Ecosystem Readiness (`P11`, `P13`–`P22`):** Harden credential/OTA/TLS/MCP boundaries, lock comparable benchmark protocols and recover baseline/optimized/helper/matched-kernel/FFI-WASM/size regressions (optimized rank 1–3 on W1–W3/W5/W6, W4 isolated), regenerate `site/` cleanly, prove double clean-root byte equality + disposable rollback, record an independent production scope decision, and deliver `$0` editor/highlighter/Compiler-Explorer/eligibility artifacts.

**Non-Goals:**
- Introducing paid infrastructure, cloud runners, paid signing services, or hardware purchases (`USD 0` ceiling).
- Allowing any vector-similarity or graph-centrality score to waive or skip a live mutant (`MUT-002` forbids any skip without formal `mut:tce_equiv` proof).
- Executing remote `git push`, GitHub Actions runs, or upstream PR submissions without explicit per-action human authorization.

## Decisions

1. **Sound Two-Tier Mutation Cascade with Formal-Only Tier-0 Pruning (vs. heuristic mutant sampling):**
   - Heuristic mutant sampling breaks completeness and risks silent release regressions. Instead, Tier-0 prunes **exclusively** when `TceProofKind` establishes IR/object byte identity (`IrIdentical`, `DuplicateMutant`) or pure CFG/DFG dead-sink unreachability (`PureDeadSink`), emitting a verifiable `mut:tce_equiv` edge with `EvidenceLevel::Proven`.
   - HyperVec `fn_ident_v1` void scores and static `idx:fn_call` reachability ONLY order the bijection queue (`v_mutant_priority`) and warn at commit time (`SHIFT-LEFT-003`). Tier-1 runs `mut:test_covers` (`tier=unit`) sorted by `edges.total_ns ASC` (~12 ms median) to kill ~78–90% of killable mutants fast; Tier-2 runs E2E/full tests only on Tier-1 survivors, with fail-closed `FullCrateFallback` when coverage is unknown.
   - `policies/mutation-assurance.toml` locks `MUT-002` (`enforce`, `halt`, `locked = true`) to reject any `status:skipped`/`status:waived`/`status:tce_equiv` lacking a matching `v_tce_equiv_mutants` proof row.

2. **Identifier-Preserving `fn_ident_v1` Alongside Structural `fn_struct_v1` (vs. modifying `fn_struct_v1`):**
   - Keeping `fn_struct_v1` alpha-normalized preserves Type-2 clone detection (`v_clones`), while adding a separate deterministic 64-byte SQ8 `fn_ident_v1` (signed feature hashing over snake_case/camelCase identifier subtokens + called symbols, zero ML dependencies) enables accurate SIMD cosine void scoring (`void_score_bps = round((1 - max_test_cos) * 10000)`) stored in `edges.samples` so `v_mutant_vector_voids` stays O(log N) with zero vector scans in SQLite.

3. **Adapter-Dir-Relative Script Resolution & Shebang Sniffing with Fail-Closed Security (vs. absolute-path manifests or shell invocation):**
   - In `crates/prpl-query/src/repo_index/adapters.rs`, when an adapter manifest uses a non-shell interpreter (`python3`, `node`, etc.) and an argument points to a relative script path (e.g., `adapters/perf_leak_consistency_adapter.py` or `perf_leak_consistency_adapter.py`), resolve it deterministically against `--adapter-dir` (or its parent if prefixed with `adapters/`) when not found relative to the target repo root, while continuing to reject `..` traversal, symlinks escaping `--adapter-dir`, and forbidden shells (`FORBIDDEN_SHELL_COMMANDS`).
   - In `crates/prpl-query/src/repo_index/walker.rs`, inspect only the first line (up to 128 bytes) of extensionless regular files for `#!` shebangs (`sh`, `bash`, `zsh`, `python`, `python3`, `node`, `ruby`, `perl`) and map them to synthetic extensions (`sh`, `py`, `js`, etc.) for built-in and adapter dispatch.

4. **Mandatory Denominator-First Parity & Independent Oracles (vs. differential-only or emission-only checks):**
   - Record every `(case_id, callable, input_class, backend, target, flags, expected, oracle)` tuple before execution, ingesting per-case `run:parity` edges bound to candidate and tool digests. Flip `require_recorded_runs = true` in `tooling/standards/parity_matrix.toml` so missing, stale, zero-run, or divergent observations always fail closed.
   - Replace emission-only embedded checks in `crates/prpl-cli/tests/stdlib_parity/harness.rs` with full compile, link, and declared-executor runs, keeping simulator and physical device results strictly separated.

5. **Single Human-Authorized Release Governance & Immutable Evidence Receipts (vs. automatic CI triggers):**
   - Reconcile `AGENTS.md`, `docs/dev/WORKFLOW.md`, and `scripts/release_pipeline.py` (`R21`, `R29`) into one release authority requiring explicit human authorization before enabling GitHub Actions, pushing tags, or submitting external PRs, with every `DONE` production task backed by a SHA-256-verified receipt.

6. **Config-Driven Pluggable External Hypergraph Storage (`[graph.storage]` + `HypergraphStorage` Trait):**
   - Define `HypergraphStorageConfig` in `crates/prpl-config` (`backend = "sqlite-local" | "sqlite-external" | "snapshot-remote"`, `path`, `cache_dir`, `endpoint`, `credential_env`, `max_db_mb`) and route all `prpl graph` CLI commands and release scripts through a single typed storage factory in `crates/prpl-query` rather than hardcoding `target/qualification/prpl-hypergraph.sqlite`.
   - Enforce fail-closed validation: reject unknown backends, path traversal, unwritable mounts, inline secrets, and SHA-256 snapshot mismatches without silently falling back to a local default DB.

7. **Codegen Vectorization, Hardware Crypto & Stripped Footprint (CompilerBench #1–#3 Contention):**
   - Extend `crates/prpl-backend-c11/src/unboxed/bounds.rs` to hoist symbolic linear-index bounds checks (`a[row_i + k]`) out of inner loops, stop `units.rs` from downgrading sharded entry units to `-Os`, expose explicit opt-in `--fp-contract=fast` (keeping strict IEEE default), add ARMv8 `__ARM_FEATURE_SHA2` (and x86 SHA-NI) fast paths in `std_crypto.c`, support unboxed 32-bit `list<u32>` storage, reduce boxing in `std_data.c`/`std_decimal.c`, and strip release `prpl` binaries so dev-container disk footprint drops dramatically from 70 MB.

## Risks / Trade-offs

- **[Risk] Flipping `require_recorded_runs = true` initially breaks local fast checks before observations are populated** -> Mitigation: Keep `graph index` distinct from `parity_matrix` release checks, provide a fast local parity ingestion command, and gate strict enforcement on the release profile while warning on stale/missing local runs.
- **[Risk] Emitting Rust `idx:fn_call` and `fn_ident_v1` vectors increases index time and DB size** -> Mitigation: Use incremental per-file `syn` extraction, store 64-byte SQ8 vectors via `Blob::reopen`, and enforce `X25` budgets (`<= 30 MB` DB, `<= 15 ms` 1k-edge batch, `<= 4 ms` vector load) in `query_plan_guard` and perf tests.
- **[Risk] Promoting 5 `perf_leak_consistency` SQL views into built-in `views.rs` could introduce query-plan regressions** -> Mitigation: Use exact `CAST('idx:...' AS BLOB)` lookups + `CROSS JOIN` driving order and add all 8 new views (3 Track-2 + 5 perf/leak) to `crates/prpl-query/tests/query_plan_guard.rs` asserting zero `SCAN incidence` / `TEMP B-TREE`.
- **[Risk] Physical hardware (GPU/FPGA/mobile/MCU) or upstream registry maintainers may be unavailable** -> Mitigation: Never fabricate execution parity; record unavailable hardware explicitly as `BLOCKED` with owner in `targets.csv`, keep simulator vs physical evidence strictly separated, and treat honest no-go eligibility findings (`P22`) as valid completion.

## Migration Plan

1. **Wave 1 — Candidate Freeze, Selector Integrity & Polyglot Indexer Ergonomics (`P01`, `P02`, External-Repo Ergonomics):** Freeze candidate metadata, reconcile 217 audit rows + 62 findings, harden selector pre-resolution & worker exit collection, land `--adapter-dir` script resolution, shebang sniffing, `prpl graph index --help` + non-standard roots, and promote the 5 `perf_leak_consistency` views.
2. **Wave 2 — Support Matrix, Mandatory Parity Observations & Sound Track-2 Mutation Engine (`P03`–`P05`, `P12`, Track 2):** Freeze 831/834 support matrix, enable `require_recorded_runs = true`, prove warm-vs-cold invalidation & `X25` budgets, ship Rust `idx:fn_call` + `fn_ident_v1` + 3 mutation views + sound Tier-0/1/2 `mutate_engine` + Z3 Theorem 3A proof + locked `MUT-002`/`SHIFT-LEFT-003`, and clear all 5 policy halts (`R28`).
3. **Wave 3 — Stdlib Oracles, Multi-Target Execution & Trust Boundaries (`P06`–`P11`):** Add independent semantic/effect oracles, run full host matrix + sanitizers, convert embedded checks to compile-link-execute fixing all 6 failing batches, fix WASI/browser/WASM-lite gaps & HTTP lesson trap, collect specialized GPU/FPGA/mobile/cross-target execution evidence, and harden credential/OTA/TLS/MCP/SBOM boundaries.
4. **Wave 4 — Locked Benchmarks, Perf Recovery, Shipped Apps & Site Integrity (`P13`–`P16`):** Freeze comparable benchmark protocol, fix baseline/optimized/helper/matched-kernel/FFI-WASM/size regressions to pass 360 ranks (1–3 on W1–W3/W5/W6), retest all shipped examples/services with final-state assertions, and regenerate `site/` cleanly.
5. **Wave 5 — Reproducible Packaging, Production Decision & `$0` Ecosystem Pilots (`P17`–`P22`):** Prove double clean-root reproducibility + disposable rollback, execute independent gate replay + second-operator drill + signed-off production decision, and deliver standalone Zed extension, highlighter pilot, local Compiler Explorer prototype, and Linguist/OpenSSF/cadence eligibility review.
