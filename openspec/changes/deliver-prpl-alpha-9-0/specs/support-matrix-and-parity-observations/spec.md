## ADDED Requirements

### Requirement: Frozen callable-by-target support matrix with zero silent drops
The compiler toolchain SHALL extract all callable IDs and `member_targets` from `crates/prpl-stdlib`, reconcile the 831 vs 834 historical callable counts across all 66 modules by stable identity, and join them to `assets/prpl/stdlib_parity` and the full backend matrix (`vm-tree`, `vm-slab`, `c11-o0`, `c11-o3`, `llvm`, `cranelift`, `wasi`, `browser`, `wasm-lite`, `embedded`, and specialized targets) in `support.csv` and `exclusions.md`. Every current `(callable, target)` pair SHALL carry either a positive execution obligation or a reviewed diagnostic test; no release requirement may be silently dropped.

#### Scenario: Missing callable-target pair fails support matrix validation
- **WHEN** a callable in `crates/prpl-stdlib` lacks both a positive execution case and a reviewed diagnostic exclusion for a declared target in `support.csv`
- **THEN** matrix validation exits non-zero identifying the exact `(module, method, target)` gap

### Requirement: Mandatory recorded parity observations in SQLite hypergraph
Per-case target execution results bound to candidate and tool digests SHALL be ingested as `run:parity` edges into the SQLite hypergraph, and `tooling/standards/parity_matrix.toml` SHALL enforce `require_recorded_runs = true` for release checks while keeping `prpl graph index` distinct. Withholding one required observation, mutating an output digest, reusing an older compiler digest, or supplying zero observations SHALL each block release.

#### Scenario: Withheld, stale, zero, or divergent parity observations fail closed
- **WHEN** release parity verification runs with 0 `run:parity` rows, one omitted backend observation, a stale compiler digest, or a mutated `output_sha`
- **THEN** `prpl graph gates --strict` exits non-zero in all four negative controls while passing on a complete matching fixture

### Requirement: Proven incremental invalidation and X25 SQLite budget enforcement
Warm `task graph-affected` decisions SHALL agree bit-for-bit with isolated cold rebuilds across nested script imports (`prpl_task` `inner.sh`), runtime headers, policy files, test selectors, Cargo feature flags, toolchain updates, concurrent writers, and restarts (`invalidation.csv`). SQLite hypergraph tests (`crates/prpl-query/tests/schema_v2.rs`, `wal_sync.rs`, `blob_vectors.rs`) SHALL enforce the documented `X25` budgets (`<= 0.5 ms` warm WAL, `<= 15 ms` 1k-edge batch, `<= 4 ms` 19k+ vector load, `<= 30 MB` DB size) and 100% of default policy IDs SHALL maintain independent positive and negative controls (`X22`).

#### Scenario: Nested input edit invalidates affected closure and X25 budgets reject regressions
- **WHEN** a nested `inner.sh` script or C11 runtime header is modified, or a SQLite hypergraph benchmark exceeds `X25` latency or `30 MB` DB size
- **THEN** warm `graph-affected` matches the cold rebuild invalidation set exactly and `X25` tests fail closed on any budget breach
