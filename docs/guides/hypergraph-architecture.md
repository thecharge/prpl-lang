# How the PRPL Hypergraph Works

PRPL stores your project structure, proofs, tests, and build history in `.prpl/hypergraph.sqlite`.
This guide explains the schema, shift-left workflow, built-in SQL CLI, external adapters, and policy packs.

---

## 1. 3-Table Hypergraph Schema & Storage

The hypergraph separates durable `SQLite` storage from fast in-memory traversals.

```mermaid
flowchart LR
    Src["Source files + External Adapters"] --> Idx["prpl graph index"]
    Idx --> DB[".prpl/hypergraph.sqlite\n(nodes, edges, incidence, node_vectors)"]
    DB --> CSR["PackedCsrGraph\n(in-memory contiguous u32 arrays)"]
    Delta["Sorted Delta Overlay\n(live edits, 23.7 us)"] --> CSR
    DB --> SQL["prpl graph query\n(20 v_* views + temp .sql views)"]
    CSR --> Q1["Impact & Affected Gates"]
    CSR --> Q2["Risk Propagation & Fuzz Targets"]
    CSR --> Q3["Incremental Mutation Selection"]
```

### Core SQLite Tables (Schema v2)

`SqliteHyperGraph` uses three core `UUIDv7` tables plus one quantized vector table:

| Table | Columns | Role |
| :--- | :--- | :--- |
| `nodes` | `id`, `key BLOB` | Stores every file, function, crate, sink, proof, and receipt key |
| `edges` | `id`, `samples`, `total_ns` | Records each hyperedge with metric counts and timing metadata |
| `incidence` | `edge_id`, `node_id`, `position` | Links ordered node roles (`0 = edge kind`, `1..n = members`) |
| `node_vectors` | `node_id`, `vec_kind`, `dim`, `qvec`, `body_t2_hash` | Stores deterministic `HyperVec` SQ8 embeddings and structural hashes |

- **Schema v2 migrations:** `SqliteHyperGraph::open` runs idempotent rolling migrations in place and preserves cached receipts.
- **Exact key encoding:** Prefix bounds on `nodes.key` enable index-only `SQLite` range scans without full table scans.

### `PackedCsrGraph` and Delta Overlay

Heavy traversals project the `incidence` table into `PackedCsrGraph`, a contiguous `u32` CSR structure in memory.
Live edits layer on top through a sorted delta overlay (`23.7 us` update cost).
Run `prpl graph verify-csr --json` to prove bit-for-bit parity between `PackedCsrGraph` and `SQLite`.
Warm sweeps on this 3,246-file repo run **5.71x faster** than `SQLite` (`47.23 ms` vs `269.44 ms`).

### Deterministic `HyperVec` SQ8 Vectors

Every indexed function receives a deterministic `HyperVec` SQ8 quantized vector in `node_vectors`.
Identical or near-identical function bodies share deduplicated dictionary slots and `body_t2_hash` signatures.
`prpl graph clones` scans only changed functions against the dictionary instead of running all-pairs comparisons.
On 16,783 functions, incremental 1-function clone checks run in **`26.07 ms`** (**56.9x faster** than `1,482.3 ms`).
Vector similarity ranks review and fuzz candidates only; it never skips required dependency or security checks.

---

## 2. Shift-Left Hypergraph Workflow

Run these six commands locally before opening a pull request or cutting a release:

```bash
prpl graph index
prpl graph affected --json
prpl graph test-crates --nextest --json
prpl graph mutate --min-score 80 --json
prpl graph gates --strict --json
prpl graph policy check --strict
```

### Step-by-Step Pipeline

1. **Incremental Indexing (`prpl graph index`):** Hashes each file and skips unchanged files immediately.
   For changed files, `prpl-query` extracts six symbol facets: signature, body hash, contracts, effects, taint sinks, and `idx:covers` links.
   Body-only edits keep downstream callers green when signatures, contracts, and effects stay unchanged.
   Inspect facet deltas with `prpl graph diff-facets <symbol> --json`.
2. **Impact Analysis (`prpl graph affected`):** Queries reverse incidence closure over `PackedCsrGraph` to list every impacted file, function, and crate.
3. **Closure-Cached Unit Tests (`prpl graph test-crates --nextest`):** Binds each crate's transitive source closure digest to the active compiler digest.
   Unchanged crates return cached pass receipts in zero milliseconds; edited closures rerun automatically.
4. **Incremental Mutation Testing (`prpl graph mutate --min-score 80`):** Reuses cached SQLite results for untouched functions.
   Reverse `idx:covers` lookups select only covering tests, and single-compile schemata switch mutants via `PRPL_MUTANT_ID`.
5. **Strict Quality Gates (`prpl graph gates --strict`):** Enforces workspace hygiene, unified analyzer findings, anti-regression invariants, and active policy packs.
6. **Policy Verification (`prpl graph policy check|test|explain`):** Evaluates external TOML policy packs, runs embedded pack self-tests, and explains rule overrides.

---

## 3. Built-In Read-Only SQL/HQL CLI (`prpl graph query`)

`prpl graph query` embeds `SQLite` directly inside `prpl`.
You need zero external `sqlite3` binaries to inspect `.prpl/hypergraph.sqlite`.

### Fail-Closed Security Guarantees

- **Read-only connection:** Opens the store with `SQLITE_OPEN_READ_ONLY` and enforces `PRAGMA query_only = ON`.
- **Prepared statement check:** Verifies `stmt.readonly()` before stepping any query.
- **DDL and DML rejection:** Rejects multi-statement SQL and mutating keywords (`INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`, `ATTACH`, `PRAGMA`, `VACUUM`).
- **Step budget:** Installs a `SQLite` progress handler (`50,000` ticks by default) to halt runaway queries.

### CLI Flags

```bash
prpl graph query [--db <path>] [--views <dir>] [--file <query.sql>] [--json] [--limit <n>] "<SQL>"
```

| Flag | Environment Variable | Purpose |
| :--- | :--- | :--- |
| `--db <path>` | — | Target hypergraph database (defaults to `.prpl/hypergraph.sqlite`) |
| `--file <query.sql>` | — | Read the SQL query from a file instead of a positional string |
| `--views <dir>` | `PRPL_QUERY_VIEWS_DIR` | Load external `.sql` `CREATE TEMP VIEW` definitions in sorted order |
| `--json` | — | Emit structured JSON (`columns`, `rows`, `row_count`, `elapsed_ms`) |
| `--limit <n>` | — | Cap maximum returned rows |

### All 20 Built-In Read-Only `v_*` Views

Every `prpl graph query` session and `hql` policy rule exposes twenty built-in read-only views:

| View | Columns | Purpose |
| :--- | :--- | :--- |
| `v_files` | `node_id, path, language, lines, parse_failed` | Indexed source files, languages, line counts, and parse status |
| `v_functions` | `node_id, file, name, language, line_start, line_end, lines, cyclomatic, cognitive` | Indexed functions across PRPL and host languages |
| `v_edges` | `edge_id, kind, label, meta_json` | All raw hyperedges with sample and timing JSON metadata |
| `v_calls` | `caller_id, caller_name, callee_id, callee_name, file` | Static function call graph edges |
| `v_imports` | `source_file, target_module` | Module imports and workspace crate dependencies |
| `v_receipts` | `receipt_id, kind, subject, status, digest, score_pct, elapsed_ms, recorded_at` | Cached gate execution receipts and scores |
| `v_mutants` | `crate_name, closure_digest, status, killed, survived, kill_pct, is_fresh` | Per-crate mutation freshness and kill percentages |
| `v_unit_tests` | `crate_name, closure_digest, status, is_fresh` | Per-crate cached unit-test freshness |
| `v_stride` | `control_id, file, title` | Indexed STRIDE security controls and owning files |
| `v_formal` | `artifact_id, path, kind` | Indexed formal proof artifacts (Z3, SMT2, Quint) |
| `v_clones` | `edge_id, signature, member_count` | Type-2 structural clone clusters from `node_vectors` |
| `v_parse_failures` | `path, language, detail` | Files with parser errors and error counts |
| `v_vectors` | `node_id, kind, dim, norm, tier1_hash, tier2_hash, updated_at` | Quantized `HyperVec` SQ8 vectors and structural hashes |
| `v_opt_candidates` | `node_id, file, name, language, lines, cyclomatic, fan_in, fan_out, has_vector, tier2_hash, clone_cluster_size, opt_score` | Ranked optimization and clone-fusion candidates |
| `v_c11_sinks` | `edge_id, file, sink, line` | Indexed C11 memory and boundary sinks |
| `v_ir_matches` | `edge_id, file, match_info, is_wildcard` | Rust IR enum match exhaustiveness records |
| `v_test_spawns` | `edge_id, file, spawn_info, is_guarded` | Test subprocess spawn `ChildGuard` records |
| `v_fn_allocs` | `edge_id, file, function_name, alloc_kind, line` | Heap allocation sites inside PRPL functions |
| `v_file_hotspots` | `file, fn_count, total_lines, max_complexity, total_opt_score, max_opt_score` | Per-file hotspot aggregates for complexity, size, and optimization score |
| `v_skill_findings` | `file, rule_id, severity, line, detail` | Security findings emitted by the external skill Markdown adapter |

### Example Queries

Find the highest-complexity functions across the workspace:

```bash
prpl graph query --limit 10 "SELECT file, name, language, cyclomatic, lines FROM v_functions ORDER BY cyclomatic DESC"
```

Check stale crates or low mutation scores as JSON:

```bash
prpl graph query --json "SELECT crate_name, kill_pct, is_fresh FROM v_mutants WHERE is_fresh = 0 OR kill_pct < 80"
```

Rank optimization candidates joined with `HyperVec` clone clusters:

```bash
prpl graph query --json "SELECT o.file, o.name, o.opt_score, o.clone_cluster_size, v.tier2_hash FROM v_opt_candidates o JOIN v_vectors v ON v.node_id = o.node_id ORDER BY o.opt_score DESC LIMIT 15"
```

Audit unguarded test subprocess spawns and wildcard IR matches:

```bash
prpl graph query "SELECT file, spawn_info FROM v_test_spawns WHERE is_guarded = 0"
prpl graph query "SELECT file, match_info FROM v_ir_matches WHERE is_wildcard = 1"
```

### External Custom `.sql` Views and Built-In Overrides

Store reusable `.sql` view files in a directory and pass `--views <dir>` (or set `PRPL_QUERY_VIEWS_DIR`).
PRPL loads `.sql` files in sorted order before enabling `PRAGMA query_only = ON`.
External view files allow only `CREATE TEMP VIEW` statements backed by read-only `SELECT` or `WITH` queries.
Any `DROP`, `CREATE TABLE`, `INSERT`, `UPDATE`, or `DELETE` statement fails closed.

Create a custom summary view (see `assets/graph_adapters/view_go_summary.sql`):

```sql
CREATE TEMP VIEW IF NOT EXISTS v_go_summary AS
SELECT file, name, cyclomatic FROM v_functions WHERE file LIKE '%.go';
```

Override a built-in `v_*` view without recompiling `prpl` (see `assets/graph_adapters/view_custom_and_override.sql`):

```sql
CREATE TEMP VIEW IF NOT EXISTS v_custom_fns AS
SELECT name, cyclomatic FROM main.v_functions;

CREATE TEMP VIEW v_functions AS
SELECT 'overridden' AS file, 'custom_fn' AS name, 99 AS cyclomatic;
```

In `SQLite`, unqualified names resolve `temp` views before `main` views.
Reference `main.v_functions` inside your temp view to wrap or filter the built-in view cleanly.

```bash
prpl graph query --views ./views --json "SELECT file, name, cyclomatic FROM v_go_summary"
```

---

## 4. External Pluggable Language Indexer Adapters (`adapters/*.toml`)

PRPL natively indexes **PRPL, Rust, C11, Python, JavaScript/TypeScript, Shell, TOML, YAML, and SMT/Quint**.
Use external adapters to index more languages (**Go, Java, Kotlin, Swift, C++**) or override a built-in extractor.
See `adapters/README.md` for the concise manifest reference.

### Adapter Manifest Schema (`adapters/*.toml`)

Place manifest files in `adapters/*.toml`, pass `--adapter-dir <dir>`, or set `PRPL_ADAPTER_DIR`.

```toml
[adapter]
id = "go-custom"
name = "Go Custom Adapter"
extensions = ["go"]
mode = "extend"
command = "python3"
args = ["adapters/go_adapter.py"]
timeout_ms = 10000
```

| Field | Required | Description |
| :--- | :--- | :--- |
| `id` | Yes | Unique adapter identifier |
| `name` | Yes | Human-readable adapter name |
| `extensions` | Yes | File extensions without a leading dot (for example `["go"]`) |
| `mode` | Yes | `"extend"` keeps built-in extractors; `"override"` replaces them for matching extensions |
| `command` | Yes | Non-shell executable name on `PATH` without slashes or `..` |
| `args` | No | Static argument list prepended before `<rel_path>` and `<abs_path>` |
| `timeout_ms` | No | Process timeout in milliseconds (default `10000`, maximum `60000`) |

### Opt-In Execution and Fail-Closed Security

External adapters stay disabled by default to protect untrusted repositories.
Pass `--allow-adapters` to opt in during indexing:

```bash
prpl graph index --allow-adapters
prpl graph index --allow-adapters --adapter-dir ./adapters
```

PRPL enforces five fail-closed security rules on every adapter run:

1. **Disabled by default:** `prpl graph index` ignores `adapters/*.toml` unless you pass `--allow-adapters`.
2. **No shell interpreters:** Rejects `sh`, `bash`, `zsh`, `fish`, `dash`, `cmd`, `powershell`, and `pwsh`.
3. **No path traversal:** Rejects slashes, backslashes, or `..` segments in `command`.
4. **Secret environment scrubbing:** Strips sensitive variables (`GITHUB_TOKEN`, `AWS_*`, `OPENAI_*`, `LD_PRELOAD`) before spawning.
5. **Hard timeouts:** Kills any adapter that exceeds `timeout_ms` and fails closed.

### NDJSON `{edge, nodes}` Contract

PRPL invokes `<command> <args...> <rel_path> <abs_path>` and writes one JSON line to stdin:

```json
{"rel_path": "src/main.go", "abs_path": "/repo/src/main.go"}
```

Your adapter writes one NDJSON object per stdout line (see `assets/graph_adapters/valid_ndjson.ndjson`):

```json
{"edge": "idx:fn", "nodes": ["file:src/main.go", "fn:src/main.go::main", "lines:12"]}
{"edge": "idx:call", "nodes": ["fn:src/main.go::main", "fn:src/main.go::helper"]}
```

Malformed JSON, empty `edge`, or empty `nodes` fail closed and abort indexing for that file.

### Concrete `extend` and `override` Examples

Inspect the tested reference adapters in `assets/graph_adapters/`:

- **Extend Go files (`assets/graph_adapters/go_extend.toml` + `assets/graph_adapters/go_adapter.py`):** Adds `idx:fn` and `idx:call` edges for `.go` files alongside built-in metadata.
- **Override Rust extraction (`assets/graph_adapters/rs_override.toml` + `assets/graph_adapters/override_rs_adapter.py`):** Sets `mode = "override"` for `extensions = ["rs"]` to replace the built-in Rust extractor.

```toml
# assets/graph_adapters/rs_override.toml
[adapter]
id = "rs-override"
name = "Rust Override Adapter"
extensions = ["rs"]
mode = "override"
command = "python3"
args = ["adapters/override_rs_adapter.py"]
timeout_ms = 10000
```

---

## 5. External Policy Packs (`policies/*.toml`)

PRPL separates domain policies from compiler code into external TOML packs under `policies/`.
Policy packs support five generic evaluators: `hql`, `prpl`, `pattern`, `metric_ratchet`, and `external_plugin`.
All `hql` and `prpl` policy rules query the same twenty `v_*` views exposed by `prpl graph query`.

Read the [Hypergraph Policy Engine Guide](policy-engine.md) for four-tier discovery, locked root rules, self-tests, and CVE response playbooks.

---

## 6. Five-State Evidence Lattice (`PROVED` to `FAILED`)

Every verification command emits a typed `EvidenceLevel` instead of an untyped pass/fail boolean:

| Level | Meaning | Enables unchecked optimizations? |
| :--- | :--- | :--- |
| `PROVED` | Mathematically verified by Z3/SMT (unsat) | Yes (via `PcoLedger`) |
| `BOUNDED` | Checked up to a finite bound or sample count | No |
| `TESTED` | Passed runtime unit, integration, or e2e tests | No |
| `UNKNOWN` | Not checked or solver timed out | No (fails closed) |
| `FAILED` | Counterexample, fault, or test failure found | No (blocks release) |

`prpl prove --json`, `prpl test --json`, `prpl graph gates --json`, and the Browser WASM runner all report this lattice.
The engine never promotes a lower evidence level to `PROVED`.

---

## 7. Proof-Carrying Optimization (`PcoLedger`)

During `prpl build`, verified facts feed directly into C11 and LLVM lowering:

- **`RegionRewind`:** Reclaims loop scratch memory at iteration boundaries when the loop cannot leak heap references.
- **`BoundsCheckElision`:** Emits direct strided loads (`1 ns/read`) when Z3 proves loop bounds stay within array length.
- **Stream fusion and buffer reuse:** Collapses chained `yield` loops and reuses unique buffers in place.

Emit and verify the optimization receipt for any build:

```bash
prpl build --backend c11 --emit-pco pco.json examples/x_algorithm/main.prpl -o /tmp/x_algo
python3 -B scripts/verify_pco_receipt.py pco.json
```

---

## 8. Using `std/graph` Inside PRPL Programs

PRPL programs build and query bounded in-memory hypergraphs directly using `std/graph`:

```prpl
use `std/graph`

let mut g = graph.new()
g = graph.add_node(g, `parse`)
g = graph.add_node(g, `check`)
g = graph.add_edge(g, [`parse`, `check`], 1)
let csr = graph.pack(g)
let hit = graph.affected(g, [`parse`])
assert(csr.node_count == 2 && hit.len == 2, `packed csr and impact match`)
```

- Runs identically on the Tier-0 VM, native C11, and LLVM inside `mem.limit` arenas.
- Programs without `use std/graph` link **zero** graph runtime code (`StdRuntimeFeatures::GRAPH`).
- See the complete runnable example in `examples/hypergraph_flow/`.

---

## 9. Unified Multi-Domain Analysis (`prpl graph analyze`)

One shared `AnalysisContext` loads `SQLite`, `PackedCsrGraph`, and SQ8 vectors once per run.
Each registered `AnalysisStrategy` borrows that context without repeating traversals.

```bash
prpl graph analyze --json
prpl graph analyze --domain sast_cxast --strict
prpl graph analyze --config pkg.toml
```

| Strategy ID | Domain | What It Checks |
| :--- | :--- | :--- |
| `sast_cxast` | Security | Secret sinks, cross-crate env-to-sink paths, `unsafe` policy, and dynamic `STRIDE` test links |
| `memory_leaks` | Memory | Transitive non-rewinding loop leaks, allocation hotspots, and C11 memory sinks |
| `perf_clones` | Performance | High-complexity or high-fan-out functions and `HyperVec` Type-2/Type-3 clones |
| `mutant_test_gaps` | Quality | Production files with mutable sites and zero unit tests before mutation runs |
| `spec_traceability` | Specs | Requirement-to-code and test links across configured Markdown spec directories |

Configure optional overrides in `pkg.toml` under `[analysis]`:

```toml
[analysis]
spec_dirs = ["specs", "docs/requirements"]
disabled_strategies = []
fail_on_severity = "High"
critical_c11_sinks = ["system", "popen", "dlopen"]
```

---

## 10. Rolling Migrations and Portable `.prplg` Snapshots

`SqliteHyperGraph::open` migrates older databases forward in place while preserving cached test and mutation receipts.
Opening a database from an unsupported future schema version fails closed without modifying data.

```bash
prpl graph migrate --json
prpl graph export graph.prplg --json
prpl graph inspect-snapshot graph.prplg --json
prpl graph import graph.prplg --json
```

Each `.prplg` archive stores a fixed header, Gzip-compressed graph payload, and SHA-256 digest.
`prpl graph import` verifies the header and checksum before modifying the target database.

---

## 11. Autonomous Polyglot Optimization & Security Audits

Autonomous agents use the PRPL hypergraph, `HyperVec` SQ8 vectors, and external adapters to audit external polyglot codebases.
Follow the [PRPL Hypergraph Optimization & Security Skill](https://github.com/thecharge/prpl-lang/blob/main/.agents/skills/prpl-hypergraph-opt-and-security/SKILL.md) (`.agents/skills/prpl-hypergraph-opt-and-security/SKILL.md`) for the complete workflow and cleanup rules.

### Four-Step Agent Audit Loop

1. **Isolated Indexing (`prpl graph index`):** Index the target repository into `/tmp/<repo>-hypergraph.sqlite` so workspace state stays clean.
   Pass `--allow-adapters --adapter-dir adapters` to enable Go AST, `adapters/perf_leak_consistency.toml`, or `adapters/skill_security.toml` nodes.
2. **Hypergraph & Vector Triage (`prpl graph query`):** Rank files with `v_file_hotspots` and pinpoint functions with `v_opt_candidates` and `v_functions`.
   Pass `--views adapters/views` to query `v_quad_loops`, `v_leak_risks`, `v_state_before_validate`, `v_nested_loop_calls`, and `v_lock_held_loops`.
   Join `v_vectors` and `v_clones` to spot duplicated code, and query `v_skill_findings` for Markdown skill threats.
3. **Exact Parity Verification:** Prototype each fix in `/tmp/<repo>-audit` and prove 100% output and edge-case parity first.
4. **Reproducible Benchmarking:** Measure warmup and median latency plus peak memory or heap allocations before filing an upstream issue.

```bash
(cd /tmp/<repo>-audit && prpl graph index \
  --db /tmp/<repo>-hypergraph.sqlite \
  --allow-adapters --adapter-dir adapters)

prpl graph query --db /tmp/<repo>-hypergraph.sqlite --views adapters/views \
  "SELECT file, name, lines, cyclomatic, opt_score FROM v_opt_candidates ORDER BY opt_score DESC LIMIT 20;"
```

### Polyglot Leak, Quadratic-Loop & Consistency Detector

Lessons from the 14-audit campaign shipped as a reusable polyglot detector pack.
The adapter (`adapters/perf_leak_consistency.toml`) scans source files and emits hypergraph edges for quadratic loops, allocations, locks, and state ordering.
The view file (`adapters/views/perf_leak_consistency.sql`) exposes five read-only temp views for instant triage.
The policy pack (`policies/perf-leak-consistency.toml`) enforces these five views as repeatable `prpl graph policy check` gates.

| View (`adapters/views/perf_leak_consistency.sql`) | Defect Class Detected |
| :--- | :--- |
| `v_quad_loops` | Nested loops and quadratic scans over growing collections |
| `v_leak_risks` | Loop allocations and unbounded maps without compaction |
| `v_state_before_validate` | State or TTL mutations executed before input validation |
| `v_nested_loop_calls` | Expensive helper calls invoked inside nested loop bodies |
| `v_lock_held_loops` | Linear or quadratic scans running while holding mutex locks |

Run the detector views or policy pack against any indexed hypergraph database:

```bash
prpl graph query --db /tmp/<repo>-hypergraph.sqlite --views adapters/views \
  "SELECT * FROM v_lock_held_loops LIMIT 20;"
prpl graph policy check --strict
```

### Real-World 14-Audit Polyglot Campaign

Agents completed `14` audits across `13` open-source repositories and `8` language ecosystems.
Target stacks covered `Python`, `Rust`, `Go`, `C11`, `JS/QML`, `Blood`, `CUDA`, and `Bash`.
The first `10` shallow-clone audits indexed `22,064` source files spanning `462.97 MB` of code (GitHub Languages API).
The next `4` audits spanned `omarchy` (`#26278`, `#26294`), `blood`, and `sglang` across `11.98M+` LoC and `814` `bin/` scripts.
Across all `14` audits, verified speedups span `5.4x` to `56,991x` with exact parity tests.

> **Non-Affiliation Disclaimer:** PRPL has no affiliation with, endorsement from, or sponsorship by any listed open-source project.
> All project names and trademarks belong to their respective owners.
> These public repositories serve solely as independent real-world benchmarks for the PRPL Hypergraph paper and guide.

| Repository | Language | Indexed / Repo Size | Hypergraph Query & Target | Verified Speedup & Memory | Upstream Issue |
| :--- | :--- | ---: | :--- | :--- | :--- |
| `NVIDIA/SkillSpector` | Python | `588` (`13.01 MB`) | `v_opt_candidates` + `v_file_hotspots` on `dependency_sources.py` (`1,071` lines) | `19.6x`–`28.3x` faster Maven; exact parity | [#1592](https://github.com/NVIDIA/SkillSpector/issues/1592) |
| `rust-lang/cargo` | Rust | `2,831` (`11.45 MB`) | `v_file_hotspots` + `v_opt_candidates` on `DependencyQueue::queue_finished` | `20.1x`–`40.2x` faster; flat bitset DP | [#18023](https://github.com/rust-lang/cargo/issues/18023) |
| `anchore/grype` | Go (adapter) | `1,434` (`4.94 MB`) | Go AST adapter + `idx:nested_loop` on `csaf.go::advisories.matches` | `133.9x`–`419.0x` faster; `642x` fewer allocs | [#4114](https://github.com/anchore/grype/issues/4114) |
| `astral-sh/uv` | Rust | `1,383` (`22.67 MB`) | `v_opt_candidates` `#1` (`497` lines, `opt_score=677`) on `to_resolution_from_packages` | `16.8x`–`29.8x` median (`54.0x` min); `130/130` tests | [#24258](https://github.com/astral-sh/uv/issues/24258) |
| `redis/redis` | C11 | `1,061` (`15.99 MB`) | `v_file_hotspots` + `v_functions` on `unblockClientWaitingReplicas` | `25.7x`–`1,553.6x` faster `WAIT` unblock | [#16662](https://github.com/redis/redis/issues/16662) |
| `ollama/ollama` | Go (adapter) | `1,623` (`18.29 MB`) | Go AST adapter + `idx:loop_hotcall` on `specialTokens.overlapsContent` | `15.9x`–`179.0x` faster; `0 B/op`, `0` allocs | [#21222](https://github.com/ollama/ollama/issues/21222) |
| `vllm-project/vllm` | Python | `5,132` (`134.91 MB`) | `v_opt_candidates` on `escape_nested_quotes_in_strings` (`vllm/`) | `106.3x`–`5,498.8x` faster fallback; exact parity | [#79567](https://github.com/vllm-project/vllm/issues/79567) |
| `pandas-dev/pandas` | Python | `2,099` (`29.52 MB`) | `v_file_hotspots` `#1` (`frame.py`, `opt_score=6679`) on `DataFrame.shift` | `12.6x`–`1,276.3x` faster; `3.0x` less RAM | [#73431](https://github.com/pandas-dev/pandas/issues/73431) |
| `biopython/biopython` | Python | `635` (`25.25 MB`) | `v_opt_candidates` on `Bio/Phylo/Consensus.py` (`Bio/`) | `27.5x`–`214.0x` faster; `3.11x` less RAM | [#5515](https://github.com/biopython/biopython/issues/5515) |
| `pytorch/pytorch` | Python | `5,278` (`186.94 MB`) | `v_opt_candidates` on `MemTracker._update_peak_stats` (`torch/`) | `13.4x`–`59.0x` faster; exact parity | [#212231](https://github.com/pytorch/pytorch/issues/212231) |
| `omacom/omarchy` | JS/QML (Go adapter) | `2,990` / `8,546` (`212,745` LoC) | Go adapter + `v_opt_candidates` on `MenuModel.js` + `Menu.qml` | `10.1x`–`57.3x` faster; `416/416` exact parity. PR `#26288` confirmed `393,472 -> 512` reads (`768x` fewer) | [#26278](https://github.com/omacom/omarchy/issues/26278) |
| `anomalyco/blood` | Blood/C (C adapter) | `9,086` / `9,491` (`6,236,473` LoC, `2.11 s`) | Custom C `.blood` adapter on `pkg/mcp/http/server.blood` | `664x`–`56,991x` idle eviction (`53.0x` catalog, `35.2x` sweep). Cut ~200 MB/sweep allocs, compacted heap, fixed `400` TTL bug; `23/23` tests + `blood check`/`lint` | [#14876](https://github.com/anomalyco/blood/issues/14876) |
| `sgl-project/sglang` | Python/Rust/CUDA | `15,730` (`5,527,757` LoC) | `perf_leak_consistency` adapter on `sgl-router/src/state/kv_events/tree.rs` (`HashTree::evict_lru`) | `5.4x`–`162.9x` (`9,722.6 ms -> 59.7 ms` at 50k nodes under `self.writer.lock()`); `45/45` parity tests | [#63964](https://github.com/sgl-project/sglang/issues/63964) |
| `omacom/omarchy` | Bash (`systemd`) | `814` `bin/` / `8,556` (`1,154,650` LoC) | `bin/omarchy-system-sleep-facetimehd::camera_users` (`270bdffd`). Replaced `/proc/[0-9]*/fd/*` `readlink` fork loop with single `find ... -lname '/dev/video*' -print0` + bash `read` | `34.0x`–`471.6x` (`27,178 ms -> 57.6 ms` at 5k FDs; `80.5 ms` at 12.5k FDs). `readlink` forks `500 -> 0`, `cat` `2 -> 0`; `8/8` edge cases | [#26294](https://github.com/omacom/omarchy/issues/26294) |

Upstream maintainers validated `omacom/omarchy#26278` via PR `#26288` within two hours (`greptile` `5/5`).
The `omarchybot` ISO worker confirmed `393,472 -> 512` reads (`768x` fewer reads).
Every issue includes an exact tested patch, full methodology, a reproducible benchmark script, and verified output parity.

---

## 12. Assertion-Linked RIPR Mutation Proving & Unified 7-Domain Model

One incremental SQLite hypergraph powers seven engineering and assurance domains without separate tool silos.
Linking test assertions and single-run traces into that same graph turns mutation testing into a formal proof problem.

### Language-Agnostic Assertion-Linked RIPR Proving

The hypergraph partitions the mutant universe $M$ into three sound, disjoint sets:

$$M = M_{\text{PROVEN\_KILLED}} \sqcup M_{\text{PROVEN\_SURVIVED}} \sqcup M_{\text{RESIDUAL}}$$

Five canonical edge kinds represent any language without solver rewrites: `ast:op`, `cfg:reach`, `dfg:flow`, `test:covers_input`, and `test:asserts`.
Z3 `5.5.0.0` verified four formal theorems across `12/12` `check-sat` obligations (`4 sat` witnesses, `8 unsat` soundness proofs):

- **Theorem 1 (`PROVEN_KILLED`):** Reachability, infection, injective DFG flow, and assertion falsification prove kills with `0%` false kills.
- **Theorem 2A–2C (`PROVEN_SURVIVED`):** Unreachable code (`2A`), non-infecting inputs (`2B`), or masked outputs (`2C`) prove survival with `0%` false survivors.
- **Theorem 3 (Rice Boundary):** Kill and survival proofs never conflict; opaque FFI, mutable aliasing, and unbounded loops stay in $M_{\text{RESIDUAL}}$.
- **Theorem 4 (Transportability):** Isomorphic hypergraphs across `.rs`, `.py`, and `.prpl` yield identical verdicts with zero solver rewrites.

Blind cosine-similarity pruning showed `76.72%` FNR on `9,289` PRPL mutants, proving similarity alone cannot skip mutants safely.
By contrast, assertion-linked RIPR achieved `0.00%` soundness error on `1,213` real PRPL mutants (`0/16` false kills, `0/89` false survivors).
On `prpl-constants` with a 1-run input trace, RIPR decided `100.0%` (`81.8%` killed, `18.2%` survived, `0.0%` residual).
That run ran `8.8x` faster than `cargo-mutastic` (`~509 ms` vs `4,485 ms`) with zero mutant builds.
Across the 5-crate static baseline, only `15.3%` of residual mutants sit on the true mutable-aliasing or FFI Rice boundary.

### Unified 7-Domain Language-Agnostic Hypergraph Architecture

One parse and one normal test run populate the hypergraph for all seven domains simultaneously:

| Domain | Shared Hypergraph Primitives | Role & Formal Guarantee |
| :--- | :--- | :--- |
| **1. Mutations** | `ast:op`, `cfg:reach`, `dfg:flow`, `test:covers_input`, `test:asserts` | Sound RIPR partition (`PROVEN_KILLED ⊔ PROVEN_SURVIVED ⊔ RESIDUAL`); only residuals run |
| **2. Security** | `cfg:reach`, `dfg:flow`, `idx:c11_sink`, `idx:skill_finding` | Source-to-sink taint, guard dominance, C11 sinks, skill/agent, and Bidi audits |
| **3. Vectors** | `node_vectors` (`HyperVec` SQ8 embeddings) | Vector-void triage, clone/hotspot ranking, and residual priority ordering |
| **4. Dependencies** | `idx:dep`, `idx:ext_dep`, `closure_digest` | Incremental `graph-affected` invalidation plus SBOM, OpenVEX, and CSAF provenance |
| **5. Optimizations** | `v_quad_loops`, `v_nested_loop_calls`, `v_lock_held_loops`, `v_leak_risks`, `v_state_before_validate` | Polyglot 5-view detector plus PCO, bounds elision, and stream fusion |
| **6. Performance** | `run:gate`, fixed-point micro-unit telemetry | Dynamic same-or-better monotonic ratchets across `W1`–`W6`, gateway RPS, and SQLite budgets |
| **7. Builds & Sizes** | `closure_digest` DAG, `.text.hot` clusters, size receipts | Incremental builds, feature dead-code stripping, and `W1`–`W6` compile/size ratchets |
