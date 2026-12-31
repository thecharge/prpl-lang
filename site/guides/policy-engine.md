# Hypergraph Policy Engine Guide

PRPL separates policy rules from compiler source code.
Every rule lives in external TOML packs or sandboxed `.prpl` scripts.
The Rust engine executes generic evaluators with zero hardcoded domain checks.
You can author, override, and test custom rules without recompiling `prpl`.

---

## 1. Quick Start

List all loaded policy packs and active rules:

```sh
prpl graph policy list
prpl graph policy list --json
```

Run embedded self-tests across all policy packs:

```sh
prpl graph policy test policies/
prpl graph policy test policies/ --json
```

Evaluate all policies against the live hypergraph and workspace:

```sh
prpl graph policy check --strict
prpl graph policy check --strict --json
```

Filter checks by language or lifecycle stage (`all`, `commit`, `release`):

```sh
prpl graph policy check --lang rust --stage commit
prpl graph policy check --stage release --strict
```

Inspect one rule and its overlay history:

```sh
prpl graph policy explain SEC-001
prpl graph policy explain QUAL-003 --overlay policies/example-experiment-overlay.toml
```

---

## 2. Four-Tier Off-Codebase Discovery

The engine merges policy packs in four deterministic tiers:

1. **Tier 1 (Root):** `--root-policy-dir <dir>` or `PRPL_ROOT_POLICY_DIR`.
2. **Tier 2 (External):** `--policy-dir <dir>` or `PRPL_POLICY_DIR`.
3. **Tier 3 (Project):** `[policy]` section in `pkg.toml`, or default `policies/`.
4. **Tier 4 (Overlay):** `--overlay <path>` or `PRPL_POLICY_OVERLAY`.

Configure project packs in `pkg.toml`:

```toml
[policy]
dir = "../org-policies"
overlays = ["policies/local-overrides.toml"]
strict_ratchet = true
baseline_file = "security/release_baseline.json"
```

Later tiers override unlocked rules freely.
Locked rules (`locked = true`) resist weakening, unlocking, or removal across every tier.

---

## 3. Built-In Off-Codebase Policy Packs

PRPL ships seven off-codebase packs under `policies/`:

| Pack File | Pack ID | Focus |
| :--- | :--- | :--- |
| `policies/root-security.toml` | `prpl.security.stride` | STRIDE controls, C11 unsafe APIs, `#![forbid(unsafe_code)]`, PRPL crypto script |
| `policies/monotonic-ratchet.toml` | `prpl.ratchet.monotonic` | Live benchmark and mutation ratchets against `security/release_baseline.json` |
| `policies/fuzz-resilience.toml` | `prpl.fuzz.resilience` | Fuzz target presence, crash traces, and OOM framing bounds |
| `policies/mutation-assurance.toml` | `prpl.mutation.assurance` | Workspace crate mutation freshness and `>= 80%` kill score |
| `policies/quality-architecture.toml` | `prpl.quality.architecture` | Function complexity, length, clone clusters, `QueryFactory`, fail-closed scripts |
| `policies/quantity-coverage.toml` | `prpl.quantity.coverage` | Indexed files, indexed functions, parse failures, unit-test freshness |
| `policies/optimization-soundness.toml` | `prpl.optimization.soundness` | C11 portability guards, non-vacuous HDL SVA, formal proofs, `prpl-opt` |

---

## 4. Read-Only Hypergraph SQL Views

Every `hql` and `prpl` rule can query twelve read-only SQL views.
The engine enforces `PRAGMA query_only = ON` and a strict VM step budget.
Write keywords (`INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`, `ATTACH`, `PRAGMA`) fail closed.

| View | Columns | Description |
| :--- | :--- | :--- |
| `v_files` | `node_id, path, language, lines, parse_failed` | Indexed source files and line counts |
| `v_functions` | `node_id, file, name, language, line_start, line_end, lines, cyclomatic, cognitive` | Indexed functions across PRPL and host languages |
| `v_edges` | `edge_id, kind, label, meta_json` | All hyperedges with sample and timing metadata |
| `v_calls` | `caller_id, caller_name, callee_id, callee_name, file` | Static function call edges |
| `v_imports` | `source_file, target_module` | Module imports and crate dependencies |
| `v_receipts` | `receipt_id, kind, subject, status, digest, score_pct, elapsed_ms, recorded_at` | Cached gate execution receipts |
| `v_mutants` | `crate_name, closure_digest, status, killed, survived, kill_pct, is_fresh` | Per-crate mutation freshness and kill scores |
| `v_unit_tests` | `crate_name, closure_digest, status, is_fresh` | Per-crate unit-test freshness |
| `v_stride` | `control_id, file, title` | Indexed STRIDE security controls |
| `v_formal` | `artifact_id, path, kind` | Indexed formal proof artifacts |
| `v_clones` | `edge_id, signature, member_count` | Type-2 structural clone clusters |
| `v_parse_failures` | `path, language, detail` | Files with parse errors |

---

## 5. Generic Evaluators

### 5.1 `evaluator = "hql"`

Runs any read-only `SELECT` or `WITH` query over `v_*` views or base tables.

- `sql`: Required read-only SQL query string.
- `expect`: `"empty"` (default) or `"non_empty"`.
- `max_rows` / `min_rows`: Optional row-count bounds.
- `max_scan_steps`: Optional `SQLite` progress step budget.
- `finding_template`: Optional format string using `{column}` placeholders.

```toml
[[policy]]
id = "MUT-001"
domain = "mutation"
languages = ["rust"]
evaluator = "hql"
mode = "enforce"
stoppable = true
locked = true
stage = "release"
params = { sql = "SELECT crate_name, kill_pct, is_fresh FROM v_mutants WHERE is_fresh = 0 OR kill_pct < 80", expect = "empty", finding_template = "{crate_name}: kill_pct={kill_pct}% fresh={is_fresh}" }
```

### 5.2 `evaluator = "prpl"`

Runs a user-authored `.prpl` script inside the sandboxed PRPL VM (`sandbox_fs = true`).

- `script`: Relative path to a `.prpl` script (resolved from the pack directory).
- `hql`: Optional read-only query passed as `{"rows": [...]}` in `args[0]`.
- `receipt_file`: Optional JSON file passed as `{"receipt": ...}` in `args[0]`.
- `max_steps`: Optional VM step cap.

The script prints one JSON verdict object to stdout:

```json
{"verdict":"pass","summary":"verified","findings":[]}
```

### 5.3 `evaluator = "metric_ratchet"`

Compares a live integer metric against `security/release_baseline.json` using exact `u128` basis points.
Missing live metrics always fail closed with `Error`.

- `direction`: `"higher_is_better"` or `"lower_is_better"`.
- `tolerance_bps`: Allowed drift in basis points (`0` under `--strict`).
- Live source: `receipt_file` + `json_pointer` (with optional `filter_field`, `filter_equals`, `value_pointer`, `aggregate`), or `hql`.

### 5.4 `evaluator = "pattern"`

Scans workspace files with zero hardcoded Rust check names.

- `paths`: Required array of files or directories.
- `extensions` / `exclude_paths`: Optional file filters.
- `forbid` / `forbid_any`: Forbidden substrings.
- `require` / `require_all`: Required substrings (`require_scope = "each_file"` or `"any_file"`).
- `ignore_comments`: Skip `//`, `#`, and `/* ... */` comments.
- `allow_lines_matching`: Exempt matching lines.
- `require_guard`: Need an enclosing `#if` guard containing this token.

### 5.5 `evaluator = "external_plugin"`

External plugins stay disabled by default for untrusted policy packs.
Pass `--allow-plugins` to opt in explicitly.
The runner rejects shell interpreters (`sh`, `bash`, `cmd`, `powershell`), strips secret env vars, and enforces `timeout_ms`.

---

## 6. Testing Custom Policies (`prpl graph policy test`)

Add `[[test]]` blocks directly inside any `.toml` pack:

```toml
[[test]]
name = "flag_large_file"
policy_id = "EXP-HQL-001"
fixture_sql = "INSERT INTO nodes(id, key) VALUES('n0', X'6964783a66696c65'), ('n1', CAST('file:src/big.rs' AS BLOB)), ('n2', CAST('lang:rust' AS BLOB)); INSERT INTO edges(id, samples, total_ns) VALUES('e1', 1500, 0); INSERT INTO incidence(edge_id, node_id, position) VALUES('e1','n0',0),('e1','n1',1),('e1','n2',2);"
expect_verdict = "fail"
expect_decision = "allow"
```

Each test runs in an isolated in-memory hypergraph with all twelve `v_*` views initialized.
Use `fixture_files` for `pattern`, `metric_ratchet`, and `prpl` workspace fixtures.
Use `fixture_metrics` for mock live metrics.
Run `prpl graph policy test <path>` to verify every rule before rollout.

---

## 7. Overriding Built-In Packs

Pass an experiment overlay via `--overlay`:

```sh
prpl graph policy check --overlay policies/example-experiment-overlay.toml
```

Toggle an unlocked rule inside an overlay file:

```sh
prpl graph policy disable QUAL-003 --overlay policies/local-overlay.toml
prpl graph policy enable QUAL-003 --overlay policies/local-overlay.toml
```

Attempting to disable or remove a locked rule fails closed.
