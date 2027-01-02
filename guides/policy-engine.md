# Hypergraph Policy Engine Guide

PRPL separates policy rules from compiler source code.
Every rule lives in external TOML packs or sandboxed `.prpl` scripts.
The Rust engine runs generic evaluators with zero hardcoded domain checks.
You can author, test, and override rules without recompiling `prpl`.

---

## 1. Quick Start

List loaded policy packs and active rules:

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

PRPL ships eight off-codebase packs under `policies/`:

| Pack File | Pack ID | Focus |
| :--- | :--- | :--- |
| `policies/root-security.toml` | `prpl.security.stride` | STRIDE controls, C11 unsafe APIs, `#![forbid(unsafe_code)]`, PRPL crypto script |
| `policies/monotonic-ratchet.toml` | `prpl.ratchet.monotonic` | Live benchmark and mutation ratchets against `security/release_baseline.json` |
| `policies/fuzz-resilience.toml` | `prpl.fuzz.resilience` | Fuzz targets, crash traces, and OOM framing bounds |
| `policies/mutation-assurance.toml` | `prpl.mutation.assurance` | Workspace crate mutation freshness and `>= 80%` kill score |
| `policies/quality-architecture.toml` | `prpl.quality.architecture` | Function complexity, length, clone clusters, `QueryFactory`, fail-closed scripts |
| `policies/quantity-coverage.toml` | `prpl.quantity.coverage` | Indexed files, indexed functions, parse failures, unit-test freshness |
| `policies/optimization-soundness.toml` | `prpl.optimization.soundness` | C11 portability guards, non-vacuous HDL SVA, formal proofs, `prpl-opt` |
| `policies/compliance-supply-chain.toml` | `prpl.compliance.supply_chain` | Zero-copyleft `deny.toml`, CycloneDX 1.6 CBOM, STRIDE registry, formal floor |

---

## 4. Read-Only Hypergraph SQL Views

Every `hql` and `prpl` rule queries eighteen read-only SQL views.
You can run interactive queries against these same views with `prpl graph query` and custom `--views` files.
See [How the PRPL Hypergraph Works](hypergraph-architecture.md) and `adapters/README.md` for CLI flags, external views, and language adapters.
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
| `v_vectors` | `node_id, kind, dim, norm, tier1_hash, tier2_hash, updated_at` | Quantized HyperVec embeddings and structural hashes |
| `v_opt_candidates` | `node_id, file, name, language, lines, cyclomatic, fan_in, fan_out, has_vector, tier2_hash, clone_cluster_size, opt_score` | Ranked compiler and PRPL optimization candidates |
| `v_c11_sinks` | `edge_id, file, sink, line` | Indexed C11 memory and boundary sinks |
| `v_ir_matches` | `edge_id, file, match_info, is_wildcard` | Rust IR enum match exhaustiveness records |
| `v_test_spawns` | `edge_id, file, spawn_info, is_guarded` | Test subprocess spawn `ChildGuard` records |
| `v_fn_allocs` | `edge_id, file, function_name, alloc_kind, line` | Heap allocation sites inside PRPL functions |

Planned views extend this schema to `v_hdl_sva`, `v_pkg_manifests`, and `v_taint_sinks`.

---

## 5. Generic Evaluators

### 5.1 `evaluator = "hql"`

Runs one read-only `SELECT` or `WITH` query over `v_*` views or base tables.

- `sql`: Required read-only SQL query string.
- `expect`: `"empty"` (default) or `"non_empty"`.
- `max_rows` / `min_rows`: Optional row-count bounds.
- `max_scan_steps`: Optional `SQLite` progress step budget.
- `finding_template`: Optional format string using `{column}` placeholders.

### 5.2 `evaluator = "prpl"`

Runs a user-authored `.prpl` script inside the sandboxed PRPL VM (`sandbox_fs = true`).

- `script`: Relative path to a `.prpl` script inside the pack root.
- `hql`: Optional read-only query passed as `{"rows": [...]}` in `args[0]`.
- `receipt_file`: Optional JSON file passed as `{"receipt": ...}` in `args[0]`.
- `max_steps`: Optional VM step cap.

The script prints one JSON verdict object to stdout:

```json
{"verdict":"pass","summary":"verified","findings":[]}
```

Symlink escapes outside the pack root fail closed with `verdict = "error"`.

### 5.3 `evaluator = "metric_ratchet"`

Compares a live integer metric against `security/release_baseline.json` using exact `u128` basis points.
Missing live metrics always fail closed with `Error`.

- `direction`: `"higher_is_better"` or `"lower_is_better"`.
- `tolerance_bps`: Allowed drift in basis points (`0` under `--strict`).
- Live source: `receipt_file` + `json_pointer` (with optional filter and aggregate), or `hql`.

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
The runner rejects shell interpreters (`sh`, `bash`, `cmd`, `powershell`), strips secrets, and enforces `timeout_ms`.

---

## 6. Authoring Recipes Across All Four Domains

Every recipe below is copy-pasteable and testable with `prpl graph policy test`.

### 6.1 Memory: Peak RSS Ratchet and PRPL Allocation Script

Combine a `metric_ratchet` RSS ceiling with a sandboxed PRPL script (`policies/rules/check_memory_budget.prpl`).

```prpl
// policies/rules/check_memory_budget.prpl
use `std/json`

fn main(args: list < text >): int {
    if args.len == 0 {
        print(json.format({ verdict: `error`, summary: `missing JSON policy input`, findings: [] }))
        return 0
    }
    let payload = args[0]
    if payload.contains(`UNBOUNDED_ALLOC`) {
        print(json.format({
            verdict: `fail`,
            summary: `unbounded allocation or RSS ceiling breach detected`,
            findings: [`UNBOUNDED_ALLOC`]
        }))
        return 0
    }
    print(json.format({ verdict: `pass`, summary: `memory budget verified`, findings: [] }))
    return 0
}
```

Pair the script with an RSS ratchet and self-tests:

```toml
[[policy]]
id = "MEM-001"
domain = "memory"
threat_ids = ["D-01", "D-06"]
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
baseline_ref = "gateway_peak_rss_kib"
params = { direction = "lower_is_better", tolerance_bps = 500, receipt_file = "benchmarks/gateway/comparison.json", json_pointer = "/runs", filter_field = "engine", filter_equals = "prpl", value_pointer = "/peak_kib", aggregate = "max" }

[[policy]]
id = "MEM-002"
domain = "memory"
threat_ids = ["D-06"]
languages = ["prpl", "rust"]
evaluator = "prpl"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
params = { script = "rules/check_memory_budget.prpl", hql = "SELECT path FROM v_files LIMIT 20" }

[[test]]
name = "mem001_halts_on_rss_regression"
policy_id = "MEM-001"
fixture_files = { "security/release_baseline.json" = "{\"metrics\":{\"gateway_peak_rss_kib\":1104.0}}", "benchmarks/gateway/comparison.json" = "{\"runs\":[{\"engine\":\"prpl\",\"peak_kib\":3456.0}]}" }
expect_verdict = "fail"
expect_decision = "halt"
```

### 6.2 Performance: Throughput and Cold Compile Ratchets

Guard throughput (`higher_is_better`) and compile latency (`lower_is_better`) against regressions:

```toml
[[policy]]
id = "PERF-001"
domain = "performance"
threat_ids = []
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
baseline_ref = "gateway_8kib_rps"
params = { direction = "higher_is_better", tolerance_bps = 500, receipt_file = "benchmarks/gateway/comparison.json", json_pointer = "/runs", filter_field = "engine", filter_equals = "prpl", value_pointer = "/summary/rate", aggregate = "median" }

[[policy]]
id = "PERF-003"
domain = "performance"
threat_ids = []
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
baseline_ref = "w1_cold_compile_ms"
params = { direction = "lower_is_better", tolerance_bps = 0, receipt_file = "benchmarks/lang_bench_360/perf_receipt.json", json_pointer = "/perf_2/w1_cold_compile_ms" }

[[test]]
name = "perf001_halts_on_rps_drop"
policy_id = "PERF-001"
fixture_files = { "security/release_baseline.json" = "{\"metrics\":{\"gateway_8kib_rps\":6386.0}}", "benchmarks/gateway/comparison.json" = "{\"runs\":[{\"engine\":\"prpl\",\"summary\":{\"rate\":5119.0}}]}" }
expect_verdict = "fail"
expect_decision = "halt"
```

### 6.3 Security: Unsafe C11 Ban and Secret Zeroization Script

Combine static `pattern` rules with a PRPL script (`policies/rules/check_crypto_zeroize.prpl`) over `v_stride`:

```toml
[[policy]]
id = "SEC-002"
domain = "security"
threat_ids = ["T-01", "T-02", "T-03", "E-02"]
languages = ["c11"]
evaluator = "pattern"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
params = { paths = ["crates/prpl-backend-c11/c_src"], extensions = ["c", "h"], ignore_comments = true, word_boundary = true, forbid_any = ["strcpy(", "sprintf(", "strcat(", "gets(", "system(", "popen("] }

[[policy]]
id = "SEC-007"
domain = "security"
threat_ids = ["I-02", "I-04"]
languages = ["prpl", "rust", "c11"]
evaluator = "prpl"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
params = { script = "rules/check_crypto_zeroize.prpl", hql = "SELECT control_id, file FROM v_stride LIMIT 20" }

[[test]]
name = "sec002_blocks_strcpy"
policy_id = "SEC-002"
fixture_files = { "crates/prpl-backend-c11/c_src/bad.c" = "void f(char *a, char *b) { strcpy(a, b); }\n" }
expect_verdict = "fail"
expect_decision = "halt"
```

### 6.4 Compliance: Zero Copyleft, Mutation Freshness, and Formal Proofs

Enforce licensing, mutation kill scores, and formal proof coverage with `pattern` and `hql`:

```toml
[[policy]]
id = "COMP-001"
domain = "compliance"
threat_ids = ["T-03", "E-03"]
languages = ["rust"]
evaluator = "pattern"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
params = { paths = ["deny.toml"], require_exists = true, ignore_comments = true, require_all = ["wildcards = \"deny\"", "\"MIT\"", "\"Apache-2.0\""], forbid_any = ["GPL-", "AGPL-", "LGPL-"] }

[[policy]]
id = "MUT-001"
domain = "mutation"
threat_ids = ["R-02", "T-03"]
languages = ["rust"]
evaluator = "hql"
mode = "enforce"
stoppable = true
locked = true
stage = "release"
params = { sql = "SELECT crate_name, status, kill_pct, is_fresh FROM v_mutants WHERE is_fresh = 0 OR kill_pct < 80 ORDER BY crate_name", expect = "empty", finding_template = "{crate_name}: status={status} kill_pct={kill_pct}% fresh={is_fresh}" }

[[policy]]
id = "COMP-004"
domain = "compliance"
threat_ids = ["R-01", "R-04"]
languages = ["*"]
evaluator = "hql"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
params = { sql = "SELECT artifact_id, path, kind FROM v_formal", min_rows = 20, finding_template = "formal artifact {path} ({kind})" }
```

### 6.5 Recursive Call-Chain Tracing (`WITH RECURSIVE`)

Use `WITH RECURSIVE ... AS MATERIALIZED` over `v_calls` to trace full callstacks.
Always cap recursion depth and guard cycles with `instr(call_path, '|' || callee || '|') = 0`.
`SEC-CHAIN-001` catches multi-hop handler chains reaching `os.run` or `fs.read` without `fs.safe_path`:

```toml
[[policy]]
id = "SEC-CHAIN-001"
domain = "security"
threat_ids = ["T-01", "E-01", "E-02"]
languages = ["prpl", "rust", "c11", "*"]
evaluator = "hql"
mode = "enforce"
stoppable = true
locked = true
stage = "all"
params = { sql = "WITH RECURSIVE chain(entry_fn, curr_fn, file, depth, sanitized, call_path) AS MATERIALIZED (SELECT caller_name, callee_name, file, 1, CASE WHEN callee_name IN ('fs.safe_path', 'dispatch_allowed_cmd') THEN 1 ELSE 0 END, '|' || caller_name || '|' || callee_name || '|' FROM v_calls WHERE caller_name LIKE '%handler%' UNION ALL SELECT ch.entry_fn, c.callee_name, c.file, ch.depth + 1, CASE WHEN ch.sanitized = 1 OR c.callee_name IN ('fs.safe_path', 'dispatch_allowed_cmd') THEN 1 ELSE 0 END, ch.call_path || c.callee_name || '|' FROM chain ch JOIN v_calls c ON c.caller_name = ch.curr_fn WHERE ch.depth < 12 AND instr(ch.call_path, '|' || c.callee_name || '|') = 0) SELECT entry_fn, curr_fn AS sink_fn, file, depth, call_path FROM chain WHERE curr_fn IN ('os.run', 'os.run_opts', 'fs.read', 'read') AND sanitized = 0 LIMIT 50", expect = "empty", finding_template = "unsanitized taint chain {entry_fn} -> {sink_fn} (depth={depth}, path={call_path})" }
```

### 6.6 Optimization-Point Enumeration (`v_opt_candidates` and `v_vectors`)

Query `v_opt_candidates` and `v_vectors` to rank compiler and PRPL optimization points.
`OPT-CHAIN-001` flags deep call chains (`depth >= 6`) and high fan-in hot paths.
`OPT-VEC-001` joins `v_opt_candidates` with `v_vectors` to surface clone and fusion clusters:

```toml
[[policy]]
id = "OPT-VEC-001"
domain = "optimization"
threat_ids = []
languages = ["prpl", "rust", "c11", "*"]
evaluator = "hql"
mode = "warn"
stoppable = false
locked = false
stage = "all"
params = { sql = "SELECT o.file AS file, o.name AS name, v.kind AS kind, v.dim AS dim, v.tier2_hash AS tier2_hash, o.clone_cluster_size AS cluster_size, o.opt_score AS opt_score FROM v_opt_candidates o JOIN v_vectors v ON v.node_id = o.node_id WHERE o.clone_cluster_size >= 2 OR o.opt_score >= 150 ORDER BY o.clone_cluster_size DESC, o.opt_score DESC LIMIT 50", expect = "empty", finding_template = "hypervec opt/clone candidate {file}::{name} (kind={kind}, dim={dim}, cluster={cluster_size}, score={opt_score})" }
```

### 6.7 Real-World Regression Case Studies Caught Permanently

Every built-in pack encodes concrete defects discovered and fixed during PRPL `v1.0.0-alpha.8.8` to `8.9`:

| Concrete Defect Fixed in PRPL | Root Cause | Permanent Policy Guard |
| :--- | :--- | :--- |
| Native loop wrong output (`collect_mutated_vars`) | Wildcard `_ => {}` skipped `While` and `Forever` IR nodes | `OPT-IR-001` (`v_ir_matches` wildcard check) |
| Gateway RSS bloat (`1,104 -> 3,456 KiB`, `3.13x`) | Conditional `http.serve_tls` forced dynamic glibc linking | `MEM-001` + `MEM-OPT-001` (`module_requires_tls_unconditionally`) |
| IEEE-754 subnormal `math.log(5e-324)` failure | Single-TU LLVM `-flto` flag dropped from codegen | `OPT-LTO-001` (`-flto` / `-flto=thin` guard) |
| `prpl-task` 385 helper-process regression | Unbounded helper spawns and unguarded child handles | `QUAL-SPAWN-001` (`v_test_spawns`) + `O1-001` |
| `examples/titan_cli` & `opencode_server` taint | Multi-hop `handler -> helper -> os.run` bypassed `fs.safe_path` | `SEC-CHAIN-001` (`WITH RECURSIVE` over `v_calls`) |
| Hybrid `ed25519+mldsa87` unpinned PQC key | `verify_mldsa87_fields` accepted unpinned trust roots | `SEC-PQC-PIN-001` (`has_pqc_trusted_keys`, `enforce_pinned_pubkey`) |
| `prpl-backend-hdl` vacuous SVA proofs | Error path fell back to constant `1'b1` assertion | `OPT-003` (forbids `unwrap_or("1'b1")`) |
| Fail-open `prpl update` & `build_pages.py` | Swallowed hypergraph errors and silent `except ValueError:` | `SEC-OTA-FAILCLOSED-001` + `QUAL-001` |

### 6.8 Regression Prevention, `O(1)` Bounds, and Meta-Policy Guards

Built-in packs map five engineering regression classes to deterministic off-codebase rules:

| Category | Policy IDs | Covered Invariants |
| :--- | :--- | :--- |
| Optimizer and IR | `OPT-IR-001`, `OPT-LTO-001`, `OPT-CHAIN-001`, `OPT-VEC-001`, `O1-001` | IR wildcards, LTO subnormals, deep chains, vector clusters, `query_plan_guard` |
| Runtime and Memory | `MEM-001`, `MEM-OPT-001`, `OPT-ALLOC-001`, `OPT-001`, `QUAL-SPAWN-001` | Gateway RSS, conditional TLS, framing caps, allocations, `ChildGuard` spawns |
| Security and Sandbox | `SEC-CHAIN-001`, `SEC-C11-SINK-001`, `SEC-PQC-PIN-001`, `SEC-OTA-FAILCLOSED-001`, `SEC-SANDBOX-001` | Taint chains, C11 sinks, PQC pinning, OTA fail-closed, VM `sandbox_fs` |
| Hardware (HDL/FPGA) | `OPT-003`, `OPT-004`, `OPT-005` | Non-vacuous `1'b1` SVA, SMT2 proofs, Quint state invariants |
| Release and Compliance | `COMP-LANG-001`, `COMP-META-001`, `COMP-VER-001`, `QUAL-001`, `QUAL-SQL-001` | Language matrix, `taint = "off"` ban, manifest drift, `QueryFactory` hygiene |

### 6.9 Related Research and Industry Standards

PRPL's policy engine builds on proven academic and industry designs:

- **Google Tricorder** (Sadowski et al., ICSE 2015, DOI `10.1109/ICSE.2015.76`): Actionable, low-noise analyzer ecosystems embedded in developer workflows.
- **GitHub CodeQL and Meta Pysa**: Declarative Datalog code-as-data queries and interprocedural taint call-chain tracking.
- **LLVM Optimization Remarks and Alive2** (Lopes et al., PLDI 2021): Bounded SMT translation validation and compiler optimization diagnostics.
- **AWS Cedar and OPA/Rego** (Cutler et al., OOPSLA 2024, `arXiv:2403.04651`): Formally analyzable, fail-closed policy languages decoupled from host code.
- **NIST SP 800-218 (SSDF v1.1) and OpenSSF SLSA v1.0**: Verifiable software supply-chain provenance and deterministic release gates.

### 6.10 Custom User Policy Authoring

Place custom packs in your repository `policies/` folder or pass `--overlay <file.toml>`.
Follow four steps for every new rule:

1. Pick an evaluator (`hql`, `prpl`, `metric_ratchet`, `pattern`, or `external_plugin`).
2. Scope `languages` and `stage` (`all`, `commit`, `release`).
3. Set `mode = "enforce"`, `stoppable = true`, and `locked = true` for security controls.
4. Add positive and negative `[[test]]` blocks, then run `prpl graph policy test policies/`.

---

## 7. Testing Custom Policies (`prpl graph policy test`)

Add `[[test]]` blocks inside any `.toml` policy pack.
Each test runs in an isolated in-memory hypergraph with all eighteen `v_*` views initialized.

- Use `fixture_sql` for `hql` and `prpl` hypergraph rows.
- Use `fixture_files` for `pattern`, `metric_ratchet`, and `prpl` workspace fixtures.
- Use `fixture_metrics` for mock live metrics.

Run every self-test before rollout:

```sh
prpl graph policy test policies/ --json
prpl graph policy test policies/example-experiment-overlay.toml --json
```

---

## 8. Overriding Built-In Packs Safely

Pass an experiment overlay via `--overlay` or `PRPL_POLICY_OVERLAY`:

```sh
prpl graph policy check --overlay policies/example-experiment-overlay.toml
```

Toggle an unlocked rule inside a local overlay file:

```sh
prpl graph policy disable QUAL-003 --overlay policies/local-overlay.toml
prpl graph policy enable QUAL-003 --overlay policies/local-overlay.toml
```

Inspect the effective mode and overlay chain for any rule:

```sh
prpl graph policy explain SEC-001 --overlay policies/local-overlay.toml
```

Attempting to weaken, disable, or remove a locked rule fails closed.
The engine keeps `mode = "enforce"`, `stoppable = true`, and `locked = true`.

---

## 9. Responding to a New CVE or New Problem Tier (5-Step Playbook)

Maintainers and PRPL users can block a new CVE without waiting for a compiler release.

1. **Author an off-codebase advisory pack:** Create `advisories/CVE-YYYY-NNNN.toml` with `hql` (`WITH RECURSIVE` over `v_calls`, `v_imports`, and `v_vectors`) or a sandboxed `.prpl` script.
2. **Prove detection with embedded tests:** Add positive and negative `[[test]]` cases for vulnerable and patched call chains, then run `prpl graph policy test advisories/CVE-YYYY-NNNN.toml`.
3. **Enumerate blast radius first:** Deploy the pack in `mode = "audit"` or `"warn"` to list every affected call chain across repositories.
4. **Lock enforcement in the Root Pack:** Promote the rule to `mode = "enforce"`, `stoppable = true`, and `locked = true` under `PRPL_ROOT_POLICY_DIR` or `--root-policy-dir`. No project overlay can disable or weaken a locked root rule.
5. **Pin deterministically in CI:** Record the pack SHA-256 alongside `prpl audit --cbom` and `prpl lock --check` so every downstream pipeline enforces it forever.

```sh
prpl graph policy test advisories/CVE-YYYY-NNNN.toml --json
prpl graph policy check --root-policy-dir advisories/ --strict
prpl audit --cbom && prpl lock --check
```
