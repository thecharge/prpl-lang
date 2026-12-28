## ADDED Requirements

### Requirement: Single-Hook Sub-20-Minute Push and Release Pipeline
The repository MUST execute all mandatory verification, packaging, release publication, and static site verification/publication gates through one unified `prpl-task` (`Taskfile.yml`) and `.githooks/pre-push` pipeline with zero `--no-verify` bypasses and zero release waivers.

#### Scenario: Cold end-to-end release under 20 minutes
- **WHEN** `prpl-task verify-all --sla 1200` runs from a cold cache with all quality, formal, security, C11, coverage, bundled mutation, conformance, example, WASM/browser, embedded/GPU/cluster, reproducible archive, and site gates enabled
- **THEN** the 12-slot LPT scheduler finishes every gate with exit code `0` in `<= 1200` seconds and commits every `run:gate` and `run:mutant` receipt to `target/qualification/prpl-hypergraph.sqlite`

#### Scenario: Idempotent push hook after verified run
- **WHEN** `git push origin main` executes `.githooks/pre-push` immediately after a passing `prpl-task verify-all` on the same clean commit
- **THEN** `.githooks/pre-push` verifies every gate against the SQLite hypergraph as `[UP-TO-DATE]` without re-running unchanged suites and completes without `--no-verify`

### Requirement: Zero-Waiver Bundled Mutation Qualification
`gate-mutations` MUST execute real bundled mutations across every changed Rust crate since `scripts/release_base.toml` plus Web StrykerJS and C11/ARM64 runtime bundles, recording every mutant outcome in the SQLite hypergraph and failing if any dirty crate scores below 80% or if zero mutants are recorded when source changed.

#### Scenario: No-op grep cannot satisfy mutation gate
- **WHEN** `target/qualification/prpl-hypergraph.sqlite` contains `0` `run:mutant` edges for a changed crate
- **THEN** `gate-mutations` runs `cargo-mutastic` on that crate's changed lines, records every `run:mutant` edge in SQLite, and fails delivery if the score is below 80%

### Requirement: Complete Hypergraph Quality and Ownership Enforcement
`prpl graph gates` MUST enforce physical file length (`<= 1000`), function cyclomatic complexity (`<= 15`), function line length (`<= 80`), nesting depth (`<= 4`), workspace-wide `unsafe_code = "forbid"`, vendor SHA-256 verification, env-reader ownership, and `prpl-diag`/`prpl-constants`/`prpl-config` ownership across Rust, C11, PRPL, JS/TS, Python, and Shell sources.

#### Scenario: Oversized or deeply nested Rust/JS function fails hypergraph gate
- **WHEN** a first-party Rust, C11, PRPL, or JS function exceeds 80 lines, CC 15, or nesting depth 4
- **THEN** `prpl graph gates` exits non-zero and prints a structured `prpl-diag` violation naming the file, symbol, rule, and measured value

### Requirement: Site Drift, Broken-Script, and Live-Pages Integrity
The static site generator (`scripts/build_pages.py`), staged pre-commit site check, `publish_pages.sh`, and `verify_live_pages.py` MUST operate cleanly with zero broken imports, keep `site/` byte-synchronized with E2E-generated docs (`docs/guides/cli-reference.md`, `docs/llms.txt`, `man/prpl.1`), and verify live `https://prpl.sndv.xyz/` digests after publication.

#### Scenario: Docs update without site rebuild blocks delivery
- **WHEN** a CLI command is added to `docs/guides/cli-reference.md` without rebuilding `site/`
- **THEN** `gate-docs-site` and `.githooks/pre-commit` fail with a drift diagnostic until `site/` is rebuilt

### Requirement: Fast Site and Hypergraph-Scoped Hotfix Release
`Taskfile.yml` MUST provide `release-site --sla 120` (for docs/site-only updates) and `release-hotfix --sla 300` (for targeted hotfixes) driven strictly by `prpl graph affected` over the SQLite hypergraph, reusing unaffected gate receipts without bypassing `.githooks/pre-push` and automatically expanding to full affected gates whenever core compiler or runtime crates change.

#### Scenario: Site-only update ships in under 120 seconds without bypassing hooks
- **WHEN** only `docs/` or `site/` files change and `PRPL_ALLOW_PAGES_WORKTREE=1 prpl-task release-site --sla 120` runs
- **THEN** `prpl graph affected` confirms compiler/runtime closures are untouched, `site/` rebuilds and passes `gate-docs-site` + `gate-standards`, `git push origin main` passes `.githooks/pre-push` via SQLite `[UP-TO-DATE]` hits, and `gh-pages` + `verify_live_pages.py` succeed within 120 seconds

#### Scenario: Leaf-crate hotfix runs only its affected transitive closure
- **WHEN** a single leaf crate changes and `PRPL_ALLOW_PAGES_WORKTREE=1 prpl-task release-hotfix --sla 300` runs
- **THEN** only the affected crate's tests, bundled mutations, security checks, packaging, push, GitHub Release, and site verification run, while untouched crates and gates reuse their verified SQLite receipts

### Requirement: Differential Oracle, Guarantee Ledger, Isolated-RSS Scaling, Concurrency, and Zero-Performance-Regression Gates
The verification pipeline MUST enforce: (1) a deterministic differential conformance & Python integer-oracle gate across supported backends (VM, C11, LLVM, Cranelift, WASM) with minimized reproducers; (2) a machine-readable Guarantee Ledger separating compile-time, validated-input, runtime, sampled, and SMT-proved claims across docs and Browser IDE; (3) an isolated-RSS and managed-bytes scaling slope gate across `1k`–`1M` inputs; (4) deterministic concurrency, Board atomic RMW, cancellation, and checkpoint recovery tests; and (5) a candidate-bound benchmark protocol enforcing that runtime, compile, and pipeline performance stays the same or improves with zero regressions.

#### Scenario: Performance regression or unbounded RSS slope fails delivery
- **WHEN** a candidate change introduces a throughput/latency regression beyond calibrated noise thresholds or a linear RSS/page growth slope across streaming/loop scaling workloads
- **THEN** the verification gate fails non-zero and blocks release publication until the regression is fixed

