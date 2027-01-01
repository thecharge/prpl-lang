# External Language Indexer Adapters

PRPL indexes built-in languages natively during `prpl graph index`.
External adapters extend or override indexing for more languages via TOML manifests.

## Manifest Schema

Place adapter manifests as `adapters/*.toml` inside your repository.
You can also set `--adapter-dir <dir>` or `PRPL_ADAPTER_DIR`.

```toml
[adapter]
id = "go-custom"
name = "Go Tree-Sitter Adapter"
extensions = ["go"]
mode = "extend"
command = "my-go-adapter"
args = ["--ndjson"]
timeout_ms = 10000
```

- `id`: Unique adapter identifier.
- `extensions`: File extensions without a leading dot.
- `mode`: Use `"extend"` to keep built-in extractors, or `"override"` to replace them.
- `command`: Non-shell executable name on `PATH` without slashes or `..`.
- `timeout_ms`: Process timeout in milliseconds (default `10000`, maximum `60000`).

## Security Model

External adapters stay disabled by default.
Pass `--allow-adapters` to `prpl graph index` to opt in.
Shell interpreters (`sh`, `bash`, `zsh`, `cmd`, `powershell`) and path traversal are rejected.
Sensitive environment variables (`GITHUB_TOKEN`, `AWS_*`, `OPENAI_*`, `LD_PRELOAD`) are stripped before launch.

## NDJSON Contract

PRPL invokes `<command> <args...> <rel_path> <abs_path>` and writes one JSON object to stdin:

```json
{"rel_path": "src/main.go", "abs_path": "/repo/src/main.go"}
```

Adapters emit one JSON object per stdout line:

```json
{"edge": "idx:fn", "nodes": ["file:src/main.go", "fn:src/main.go::main", "lines:12"]}
{"edge": "idx:call", "nodes": ["fn:src/main.go::main", "fn:src/main.go::helper"]}
```

Malformed JSON or empty `edge` and `nodes` fields fail closed.

## Querying With External Views

Use `prpl graph query` to run read-only SQL against the hypergraph:

```sh
prpl graph query --views ./views --json "SELECT file, name FROM v_functions"
```

External `.sql` files in `--views` (or `PRPL_QUERY_VIEWS_DIR`) load in sorted order.
View files may only contain `CREATE TEMP VIEW` statements with `SELECT` or `WITH` bodies.
A temp view with a built-in view name overrides that view for the query.

## Built-In Skill Security Adapter

`adapters/skill_security.toml` runs `adapters/skill_security_adapter.py` on skill Markdown files.
It emits `idx:skill`, `idx:skill_finding`, and `idx:skill_ioc` hyperedges.
It detects hidden Unicode, pipe-to-shell commands, credential exfiltration, prompt overrides, and unpinned fetches.
Enable it with `prpl graph index --allow-adapters`.

## Built-In SBOM And VEX Adapter

`adapters/sbom_vex.toml` runs `adapters/sbom_vex_adapter.py` on CycloneDX, SPDX, OpenVEX, and CSAF VEX JSON files.
It fast-exits on unrelated JSON files.
It emits `idx:sbom_pkg`, `idx:vex_status`, and `idx:vex_violation` hyperedges.
It flags `not_affected` VEX statements that omit a valid justification.
Enable it with `prpl graph index --allow-adapters`.

## Built-In Performance, Leak, And Consistency Adapter

`adapters/perf_leak_consistency.toml` runs `adapters/perf_leak_consistency_adapter.py` on `.rs`, `.py`, `.c`, `.h`, `.go`, `.js`, `.ts`, `.qml`, `.blood`, `.prpl`, and `.sh` files.
It emits `idx:quad_loop_call`, `idx:fn_has_loop`, `idx:loop_call_target`, `idx:lock_held_loop`, `idx:unbounded_growth`, and `idx:state_before_validate` hyperedges.
Pair it with `adapters/views/perf_leak_consistency.sql` and `policies/perf-leak-consistency.toml`:

```sh
prpl graph index --db /tmp/audit.sqlite --allow-adapters --adapter-dir adapters
prpl graph query --db /tmp/audit.sqlite --views adapters/views "SELECT * FROM v_quad_loops ORDER BY weight DESC LIMIT 20;"
prpl graph query --db /tmp/audit.sqlite --views adapters/views "SELECT * FROM v_nested_loop_calls LIMIT 20;"
prpl graph query --db /tmp/audit.sqlite --views adapters/views "SELECT * FROM v_lock_held_loops LIMIT 20;"
prpl graph query --db /tmp/audit.sqlite --views adapters/views "SELECT * FROM v_leak_risks LIMIT 20;"
prpl graph query --db /tmp/audit.sqlite --views adapters/views "SELECT * FROM v_state_before_validate LIMIT 20;"
```

### External Repo CWD Note For Relative Adapter Script Paths

When indexing an external repo with `--adapter-dir /path/to/prpl-lang/adapters`, `run_adapter_for_file` sets `current_dir(root)` to the external repo.
Relative script paths like `adapters/perf_leak_consistency_adapter.py` fail from that working directory.
`validate_manifest` in `crates/prpl-query/src/repo_index/adapters.rs` should resolve relative non-flag `args` against `path.parent()` or its parent directory.
Until then, index from `prpl-lang` or use a temporary manifest copy with absolute script paths.

## Built-In Mutation Triage Views

`adapters/views/mutant_triage.sql` defines index-backed read-only temp views for mutation triage:

- `v_mutant_priority`: ranks workspace crates by kill-rate deficit below 80%, surviving mutants, and complexity hotspot density.
- `v_mutant_survivor_hotspots`: ranks crate source files with surviving mutants alongside function count, line count, and maximum cyclomatic complexity.

```sh
prpl graph query --views adapters/views "SELECT * FROM v_mutant_priority ORDER BY priority_score DESC LIMIT 20;"
prpl graph query --views adapters/views "SELECT * FROM v_mutant_survivor_hotspots ORDER BY hotspot_priority_score DESC LIMIT 20;"
```
