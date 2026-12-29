# Specification: Incremental Full Codebase Pipeline

## Purpose

Define the incremental full codebase pipeline requirements for PRPL.

## Requirements

### Requirement: Sub-20-minute release pipeline with universal content-addressed stage receipts
Every verification stage in the local-first release pipeline (tests, formal proofs, benchmarks/`http_ping`, fuzzing, conformance, WASM/Chromium, docs/site, mutation testing, coverage, spell check, security) SHALL emit a content-addressed receipt keyed by exact input Merkle digest, transitive dependency digests, toolchain digest, and policy digest, completing end-to-end in under 20 minutes while proving 100% of `HEAD`.

#### Scenario: Incremental release after localized edit
- **WHEN** a developer modifies a single hook or doc file and runs `./release.sh --dry-run`
- **THEN** all unaffected stages carry forward their verified receipts in `O(1)`, only affected stages and reverse dependents execute fresh, removed units are pruned from the manifest, and the full release completes well under 20 minutes

#### Scenario: Transitive input change invalidates cached receipt
- **WHEN** a shared C11 runtime header or Rust core crate changes
- **THEN** every stage whose transitive dependency graph includes that file experiences a cache miss and executes fresh verification

### Requirement: Transparent selective test exclusion and granular benchmark execution controls
`./release.sh` SHALL support explicit, auditable CLI controls to exclude specific test suites (`--exclude-tests <suite1,suite2>`) and select benchmark execution mode (`--bench=none` | `--bench=all` | `--bench=<single-or-csv>`), recording every exclusion or benchmark selection transparently in the release manifest rather than executing all benchmarks unconditionally on every invocation.

#### Scenario: Operator runs release with selective benchmark and test flags
- **WHEN** an operator invokes `./release.sh --dry-run --bench=none --exclude-tests=hil_mcu` or `./release.sh --dry-run --bench=observability_otlp`
- **THEN** `./release.sh` skips excluded suites, executes only the requested benchmark mode (none, single, subset, or all), carries forward valid cached receipts where applicable, and records the exact selection in the release manifest

### Requirement: Full-codebase incremental mutation testing without narrowing
Mutation testing SHALL cover the entire workspace across all Rust crates, C11 runtime (Mull), and Web IDE (Stryker) with per-function/file incremental receipt caching, and SHALL fail any release if any active crate or runtime module lacks a valid mutation receipt.

#### Scenario: Unchanged functions reuse verified mutation receipts
- **WHEN** `.cargo/mutants.toml` targets the full workspace and one function in one crate is edited
- **THEN** untouched functions reuse prior killed/unviable receipts, only the modified function's mutants execute fresh, and the sealed release manifest proves 100% workspace mutation qualification

### Requirement: Dynamic full-codebase coverage, spell-check, and STRIDE security gates
Coverage, spell-check, and STRIDE security gates SHALL dynamically discover every workspace crate, C11 runtime unit, doc/template/diagnostic surface, and security boundary—failing closed when new code lacks coverage, spelling verification, or boundary security controls.

#### Scenario: Adding a new workspace crate enforces coverage and security automatically
- **WHEN** a new crate is added to `Cargo.toml` without tests or security mapping
- **THEN** the dynamic coverage and STRIDE gates automatically detect the new crate and fail the release until verified receipts exist
