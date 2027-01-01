## ADDED Requirements

### Requirement: Relative adapter script path resolution against `--adapter-dir`
`crates/prpl-query/src/repo_index/adapters.rs` SHALL resolve relative adapter script arguments (e.g., `adapters/perf_leak_consistency_adapter.py` or `perf_leak_consistency_adapter.py`) deterministically against the configured `--adapter-dir` (or its parent when the argument starts with the adapter directory's basename) when indexing external repositories whose working root does not contain the adapter script, while strictly preserving `..` path-traversal rejection, symlink containment inside `--adapter-dir`, and `FORBIDDEN_SHELL_COMMANDS` enforcement.

#### Scenario: Indexing an external repo with `--adapter-dir` resolves adapter scripts without copying them
- **WHEN** `prpl graph index --allow-adapters --adapter-dir /path/to/prpl/adapters` runs against an external repository (such as `sgl-project/sglang` or `omacom/omarchy`)
- **THEN** `perf_leak_consistency.toml`'s relative Python adapter script resolves cleanly against `--adapter-dir` and emits validated NDJSON edges, while any `../` traversal argument still fails closed

### Requirement: Extensionless shebang sniffing for script directories
`crates/prpl-query/src/repo_index/walker.rs` SHALL inspect the first line (bounded to `<= 128` bytes) of extensionless regular files for `#!` shebangs (`sh`, `bash`, `zsh`, `python`, `python3`, `node`, `ruby`, `perl`) and dispatch matching files under their inferred language extension (`sh`, `py`, `js`, etc.) to built-in extractors and matching adapters so Linux `bin/` directories index automatically.

#### Scenario: Extensionless bash and python scripts in `bin/` are indexed automatically
- **WHEN** `prpl graph index --allow-adapters` indexes a repository containing extensionless `bin/omarchy-update` (`#!/bin/bash`) and `bin/tool` (`#!/usr/bin/env python3`)
- **THEN** both files are discovered, indexed as `sh` and `py` respectively, and dispatched to matching adapters without manual `--include` overrides

### Requirement: `prpl graph index --help` and non-standard polyglot root discovery
`crates/prpl-cli/src/commands_graph.rs` SHALL support `prpl graph index --help` / `-h` printing all flags (`--db`, `--root`, `--include`, `--exclude`, `--allow-adapters`, `--adapter-dir`, `--json`) with exit code 0, and `POLYGLOT_INDEX_ROOTS` in `crates/prpl-query/src/repo_index/walker.rs` SHALL include `bin`, `shell`, `install`, and `default` alongside `cmd`, `internal`, `pkg`, `lib`, `packages`, and `app` when `--allow-adapters` is active and `--include` is empty.

#### Scenario: `prpl graph index --help` exits 0 and external repos with `bin/` or `install/` roots index out of the box
- **WHEN** a user runs `prpl graph index --help` or runs `prpl graph index --allow-adapters` on a repository whose code lives in `bin/`, `shell/`, `install/`, or `default/`
- **THEN** `--help` prints structured usage and exits 0, and all four non-standard roots are discovered and indexed automatically

### Requirement: Built-in promotion of the 5 `perf_leak_consistency` SQL views
`crates/prpl-query/src/sqlite_store/views.rs` SHALL promote `v_quad_loops`, `v_leak_risks`, `v_state_before_validate`, `v_nested_loop_calls`, and `v_lock_held_loops` (from `adapters/views/perf_leak_consistency.sql`) into built-in read-only `CREATE VIEW IF NOT EXISTS` policy views with exact `BLOB` key lookups and `CROSS JOIN` driving order, verified for zero `SCAN incidence` / `TEMP B-TREE` plans in `crates/prpl-query/tests/query_plan_guard.rs`.

#### Scenario: Built-in perf/leak/consistency views work without loading external SQL files
- **WHEN** `prpl graph policy` or `sqlite3` queries `v_quad_loops`, `v_leak_risks`, `v_state_before_validate`, `v_nested_loop_calls`, or `v_lock_held_loops` on a freshly indexed hypergraph DB
- **THEN** all 5 views exist out of the box and pass `query_plan_guard` with zero full-table scans
