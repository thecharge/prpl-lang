## ADDED Requirements

### Requirement: Unified hypergraph regression gates and requirements-directed closure
`prpl graph gates --strict` SHALL execute both structural and unified quality gates in `< 500 ms` with honest `EvidenceLevel` (`TESTED`/`BOUNDED`), enforcing IR wildcard exhaustiveness, security-boundary dominance (`SOCK_CLOEXEC`/`MSG_NOSIGNAL`), canonical `EvidenceReceipt` identity, 8-backend differential parity, embedded `#ifdef` safety, CI workflow contracts, test `ChildGuard` RAII, perf baselines, and requirements-directed `req -> inv -> test -> backend` closure.

#### Scenario: Silent IR wildcard or bypassed security validator fails pre-commit gates
- **WHEN** a match over `PirStmt`/`PirExpr` introduces a silent `_ => {}` fallthrough or a network sink bypasses a registered validator in `security/validators.toml`
- **THEN** `prpl graph gates --strict` exits non-zero identifying the exact file, symbol, and violated invariant

### Requirement: Path-contextualized `prpl graph` I/O errors and fail-closed unpopulated store handling
`prpl graph` subcommands (`crates/prpl-cli/src/commands_graph.rs`, `crates/prpl-query/src/repo_index/`) SHALL include the exact missing file or directory path in every I/O error message (never bare `No such file or directory (os error 2)`), and `prpl graph verify-csr` (`crates/prpl-query/src/packed_csr.rs`) and `prpl graph gates` SHALL fail closed (or emit an explicit `unpopulated_store` status with non-zero exit) when 0 files/nodes are indexed.

#### Scenario: Missing path and empty 0-node store report actionable fail-closed diagnostics
- **WHEN** `prpl graph index --json` or `prpl graph gates --json` encounters a missing path, or `prpl graph verify-csr --json` runs against an empty 0-node/0-edge SQLite store
- **THEN** I/O errors include the exact missing path and `verify-csr`/`gates` fail closed (or emit explicit `unpopulated_store`) with a non-zero exit instead of returning a passing receipt

### Requirement: SQLite Schema v2, WAL CSR sync, centered HyperVec, and debt advisor
`prpl-query` SHALL migrate to Schema v2 (64-bit integer OIDs, 16-byte UUIDv7 BLOBs, `WITHOUT ROWID`, `QueryFactory::prefix_bounds`, `KeysetCursor`, WAL `O(|delta|)` CSR sync, zero-copy `Blob::reopen` vectors), implement centered `HyperVec` + bidirectional CSR search + Q16.16 GBDT mutant prioritization, and expose `prpl graph debt` + `< 10 ms` LSP advisories (`ADV001–ADV004`).

#### Scenario: Query plan guard prevents full table scans on hot hypergraph queries
- **WHEN** `cargo test --locked -p prpl-query --test query_plan_guard` runs
- **THEN** zero hot queries exhibit `SCAN incidence` or `TEMP B-TREE` plans and DB footprint shrinks by `>= 8x`

### Requirement: Production compiler and runtime verification suites matching Rust, Zig, Go, OCaml, LLVM, and SQLite standards
PRPL's test infrastructure SHALL include:
- Rust `compiletest`-style golden `ui`/`compile-fail` diagnostic snapshots with `PRPL_BLESS=1`,
- Csmith/YARPGen-style typed random-program differential fuzzing across all 5 backends (`vm`, `c11`, `llvm`, `cranelift`, `wasm`) with checked-in `fuzz/corpus/`,
- Zig-style QEMU user-mode execution of cross-compiled `aarch64`, 32-bit `armv7`, and `riscv64` binaries,
- SQLite-style systematic `1..K` allocation OOM fault injection under `ASan+UBSan+LSan` and torn-WAL/`SIGKILL` crash recovery tests,
- Go `-race`-style ThreadSanitizer concurrency tests over compiled C11 PRPL programs,
- OCaml/Swift-style IR round-trip, optimizer idempotence (`opt(opt(p)) == opt(p)`), and output determinism verification, and
- HyperDB v4 compiler/runtime regression gates covering representative typed records, pure pipe fusion, `cap`, `mem.limit`, native SIMD, FFI input/layout errors, VM/C11 (`tree` + `slab`) and LLVM parity, emitted-code/performance receipts, and strict zero-test-invocation rejection (never counting 0 executed tests as passing).

#### Scenario: Differential fuzzer, OOM sweep, TSan, QEMU cross-execution, and zero-test-invocation guard pass fail-closed
- **WHEN** the production compiler and runtime test suites execute against a release candidate and a test harness invokes a filter matching zero tests
- **THEN** 0 backend divergences, 0 sanitizer/TSan/LSan errors, 0 torn-WAL corruptions, and byte-exact cross-architecture outputs are verified, and any zero-test invocation fails closed instead of reporting a pass
