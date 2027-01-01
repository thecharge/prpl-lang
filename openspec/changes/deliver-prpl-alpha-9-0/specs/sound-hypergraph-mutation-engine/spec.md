## ADDED Requirements

### Requirement: Rust `idx:fn_call` indexing and identifier-preserving `fn_ident_v1` HyperVec embeddings
`crates/prpl-query/src/pipeline.rs` and `rust_ast.rs` SHALL emit `idx:fn_call` edges for all Rust `.rs` files (populating `fan_in`, `fan_out`, `downstream_reach`, and static test-to-function call distance in `v_calls`), and `crates/prpl-query/src/vector_embed.rs` SHALL compute deterministic 64-byte SQ8 `fn_ident_v1` vectors via signed feature hashing over snake_case/camelCase identifier subtokens and called symbols with zero ML dependencies, persisting `void_score_bps = round((1 - max_test_cos) * 10000)` on `mut:site` edges.

#### Scenario: Indexing workspace populates Rust `v_calls` and `fn_ident_v1` vectors
- **WHEN** `prpl graph index` indexes the PRPL Rust workspace
- **THEN** `v_calls` contains non-zero Rust `idx:fn_call` edges covering workspace functions and `node_vectors` contains deterministic 64-byte `fn_ident_v1` blobs reproducible across runs

### Requirement: Zero-SCAN mutation hypergraph schema and SQLite views
`crates/prpl-query` SHALL emit `mut:site`, `mut:tce_equiv`, `mut:test_covers`, and `mut:subsumes` hyperedges and expose three zero-`SCAN` built-in SQLite views (`v_tce_equiv_mutants`, `v_mutant_vector_voids`, `v_mutant_priority`) using `MATERIALIZED` CTEs, exact `BLOB` key lookups, and `CROSS JOIN` driving order verified by `query_plan_guard`.

#### Scenario: Query plan guard confirms zero full-table scans on all three mutation views
- **WHEN** `cargo test --locked -p prpl-query --test query_plan_guard` executes `EXPLAIN QUERY PLAN` on `v_tce_equiv_mutants`, `v_mutant_vector_voids`, and `v_mutant_priority`
- **THEN** zero `SCAN incidence` or `TEMP B-TREE` plans appear

### Requirement: Sound two-tier mutation engine preserving Theorem 3A (100% kill-set completeness)
`crates/prpl-query/src/mutate_engine/{incremental.rs,runner.rs}` SHALL execute a sound three-stage pipeline:
1. **Tier 0 (Formal Equivalence Pruning, 0% FNR):** Prune ONLY when `TceProofKind::{IrIdentical, DuplicateMutant, PureDeadSink}` formally proves equivalence, recording `mut:tce_equiv` with `EvidenceLevel::Proven`.
2. **Bijection Priority Queue:** Order all remaining live mutants by `v_mutant_priority` with zero heuristic drops.
3. **Tier 1 -> Tier 2 Cascade:** Run `mut:test_covers` (`tier=unit`) sorted by `edges.total_ns ASC` to short-circuit kills early, and run Tier-2 E2E/full tests (or fail-closed `FullCrateFallback` when coverage is empty) on every Tier-1 survivor.
No vector threshold or centrality score may ever emit `status:killed` or `status:skipped`. Theorem 3A completeness SHALL be encoded and verified `unsat` in `formal/smt/` with a failing negative control.

#### Scenario: Unsound heuristic skip is impossible and Tier-1 survivor escalates to Tier-2
- **WHEN** a live mutant lacks a `mut:tce_equiv` proof and survives all Tier-1 unit tests
- **THEN** `mutate_engine` executes Tier-2 / `FullCrateFallback` tests before classifying the mutant as `Survived`, and Z3 verifies `unsat` on Theorem 3A completeness

### Requirement: Locked `MUT-002` policy, `SHIFT-LEFT-003` void warning, and full proof/mutation reconciliation
`policies/mutation-assurance.toml` SHALL keep `MUT-001` locked (`enforce`, `halt`, `kill_pct >= 80`, `is_fresh = 1`), add locked `MUT-002` (`enforce`, `halt`, `locked = true`) halting on any `status:skipped`/`status:waived`/`status:tce_equiv` mutant lacking a matching `v_tce_equiv_mutants` proof, and add `SHIFT-LEFT-003` (`warn`, `commit`) surfacing `v_mutant_vector_voids` hotspots proactively. `P12` reconciliation (`mutation.csv`, `proof-index.json`) SHALL record per-crate total/caught/missed/unviable/timeout/missing counts, bind cache keys to mutant ID + source + tests + flags + tool + graph closure, agree between full and incremental runs, report `verify_formal.sh` timing separately from logical outcomes (`R19`), carry zero old alpha waivers, and clear all 5 historical policy halts (`R28`).

#### Scenario: Unsound skipped mutant halts `MUT-002` and policy suite exits without halts
- **WHEN** a test fixture inserts `status:skipped` without a `mut:tce_equiv` edge
- **THEN** `MUT-002` returns `verdict = fail, decision = halt`, while the reconciled release repository passes `MUT-001`, `MUT-002`, `PERF-005`, `PERF-011`, `PERF-012`, and `QTY-004` with zero halts
