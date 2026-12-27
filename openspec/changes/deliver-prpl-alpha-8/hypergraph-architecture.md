# Unified 3-Table UUID Hypergraph: Indexed Codebase, Query-Driven Gates & PRPL Compiler

**Scope:** PRPL `1.0.0-alpha.8.6` foundation and future-proof architecture for `alpha.9`, `beta`, and `1.0`.
**Status:** Normative design backing sections 51 and 52 of [tasks.md](tasks.md).

---

## 1. Architectural Principle: Index Once, Query Everything

Instead of running disconnected external linters, complexity scanners, security scanners, doc checkers, and mutation tools and scraping their logs into a database, PRPL **indexes the entire codebase (all languages, docs, manifests, and tests) directly into one 3-table UUID SQLite hypergraph**.

Every quality gate — **linting, cyclomatic complexity, coding guidelines, security/taint/STRIDE/licensing, mutation-site selection & batching, language completeness, and release readiness** — becomes a **deterministic SQL query** over that indexed hypergraph. Only actual test execution (unit, integration, E2E, batched mutation runs) happens outside the database, recording real `(samples, total_ns)` back into `edges`.

The **PRPL compiler itself** uses the exact same 3-table UUID hypergraph so PRPL programs get the same query-driven linting, complexity checking, security/taint analysis, SMT obligation extraction, batched mutation testing, and iterative early-cutoff compilation end-to-end.

---

## 2. Exact 3-Table UUID Schema (Zero Extra Columns)

```sql
CREATE TABLE nodes (
    id  TEXT PRIMARY KEY,          -- deterministic UUIDv5(PRPL_NODE_NS, key)
    key BLOB UNIQUE NOT NULL
);

CREATE TABLE edges (
    id       TEXT PRIMARY KEY,     -- deterministic UUIDv5(PRPL_EDGE_NS, ordered_tuple + nonce)
    samples  INTEGER NOT NULL,
    total_ns INTEGER NOT NULL
);

CREATE TABLE incidence (
    edge_id  TEXT NOT NULL,
    node_id  TEXT NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (edge_id, position)
);

CREATE INDEX incidence_by_node
ON incidence(node_id, edge_id);
```

- **Deterministic UUIDv5 IDs:** Every entity (`crate`, `file`, `fn`, `call`, `branch`, `mutable_site`, `unsafe_use`, `secret_sink`, `env_read`, `license`, `doc_sentence`, `builtin`, `stride_threat`, `test`, `compiler_pass`) gets the exact same UUID across machines, languages, and runs.
- **Collision-free merging:** Parallel workers, multi-language indexers, and distributed PRPL compiler runs merge edges without primary-key conflicts.

---

## 3. Layer 1: End-to-End Multi-Language Codebase Indexing (All Languages)

Every tracked file in the repository is indexed directly from source into ordered hyperedges:

| Language / Artifact | Indexed Entities (`nodes`) | Indexed Structural Hyperedges (`incidence` tuples) |
| --- | --- | --- |
| **Rust** (`crates/**/*.rs`) | Crates, deps, files, functions, branches, `unsafe`, `todo!`/`unwrap`, calls, mutable sites, `#![forbid(unsafe_code)]`, tests | `[idx:fn, lang:rust, unit, file, fn, cc_bucket, fnlen_bucket]` (`samples = cc`), `[idx:lint, lang:rust, rule, file, loc]`, `[idx:mut_site, lang:rust, unit, file, fn, op, line]`, `[idx:call, caller_fn, callee_sym]` |
| **C11** (`runtime/**/*.{c,h}`, `crates/**/c_src/**/*.{c,h}`) | C units, functions, branches, raw pointer/alloc/overflow ops, mutable sites | `[idx:fn, lang:c11, unit, file, fn, cc_bucket, fnlen_bucket]`, `[idx:mut_site, lang:c11, unit, file, fn, op, line]`, `[idx:security, lang:c11, rule, file, line]` |
| **PRPL** (`**/*.prpl`) | Modules, `fn`, `test`, `record`, `enum`, `@requires`/`@ensures`, calls, branches, mutable sites | `[idx:fn, lang:prpl, unit, file, fn, cc_bucket, fnlen_bucket]`, `[idx:test, lang:prpl, unit, file, test]`, `[idx:contract, file, fn, kind]`, `[idx:mut_site, ...]` |
| **JS / TS** (`web/**`, `editors/vscode-prpl/**`) | Modules, functions, branches, `any` casts, `eval`/`innerHTML`, mutable sites | `[idx:fn, lang:js, unit, file, fn, cc_bucket, fnlen_bucket]`, `[idx:lint, lang:js, rule, file, line]`, `[idx:security, lang:js, rule, file, line]` |
| **Python & Shell** (`scripts/**`, `tests/**`, `tooling/**`, `.githooks/**`) | Modules, functions, branches, `os.environ` / env reads, `shell=True`, mutable sites | `[idx:fn, lang:python\|shell, unit, file, fn, cc_bucket, fnlen_bucket]`, `[idx:env_read, file, key, line]`, `[idx:lint, ...]` |
| **Docs & Policies** (`docs/**/*.md`, `security/stride.toml`, `Cargo.lock`, `tooling/standards/readers.csv`) | Doc sentences (`>20` words), STRIDE threats & controls, crate licenses, reviewed readers | `[idx:guide_prose, file, line, bucket]` (`samples = word_count`), `[idx:stride, threat, control]`, `[idx:license, crate, spdx, policy_bucket]` |

---

## 4. Layer 2: Every Gate Is a Deterministic SQL Query Over `incidence_by_node`

| Gate | Pure SQL Query Over Indexed Hypergraph | Action / Output |
| --- | --- | --- |
| **1. Linting** | Intersect `idx:lint` with `rule:*` (forbidden `unsafe`, `todo!`, TS `any`, `eval`, banned shell/Python patterns) | Zero rows = PASS; exact `(lang, rule, file, line)` on FAIL. |
| **2. Complexity & Coding Guides** | Intersect `cc_bucket:over_15`, `fnlen_bucket:over_80`, `loc_bucket:over_1000`, `prose_bucket:over_20_words` | Enforces PRPL coding guidelines across Rust, C11, PRPL, JS/TS, Python, Shell, and Docs in one query. |
| **3. Security & AppSec** | Intersect `idx:security` (hardcoded secrets, weak crypto, unsafe sinks), `idx:license` (`policy:copyleft`), `idx:env_read` minus reviewed `surface:reader`, `idx:stride` threat→control→test completeness, and Recursive CTE taint flow `source → call → sink` | Complete security posture in < 20ms SQL. |
| **4. Mutation Testing (Query → Batch)** | Query `idx:mut_site` joined with `idx:dep` / changed `file:*` via Recursive CTE → emits the exact minimal batch of `(unit, file, fn, op, line)` sites + covering tests to execute in batch → writes real `(samples, total_ns)` back into `edges` | Mutation testing is driven *by* the hypergraph instead of blindly scanning 16 crates. |
| **5. Formal Verification (`idx:formal`)** | Intersect `idx:formal` across `solver:cbmc` (8 C11 harnesses), `solver:alive2_smt` (12 IR refinement proofs), `solver:quint` (3 TLA+ models), `solver:z3_cvc5_carcara` (16 Alethe certificates), and `solver:prpl_smt` (`@requires`/`@ensures` contracts), linked to owning crates/files | Recursive CTE selects ONLY affected formal suites on code change; verifies every suite keeps both positive and negative-control obligations. |
| **6. Quality & Release Gates** | Single SQL rollup across all 5 query packs + `idx:lang_def` completeness (every builtin × target × doc × test) + timed test edges | One unified verifiable release verdict (`target/delivery/unified-hypergraph-report.md` & `.json`). |

---

## 4.1 Release Chain Diff: What Is Removed vs What Stays (and How)

| Release Chain Component | Removed or Stays? | How It Works After the Hypergraph |
| --- | --- | --- |
| **Disconnected file-tree scanners** (`check.py`, `complexity.py`, `readers.py`, `backend_parity.py`, `verify_source_secrets.py`, prose/doc checks) | **REMOVED as separate full-tree scans** | Replaced by **1 single 12-second codebase index** into the 3-table UUID hypergraph + millisecond SQL gate query packs (`idx:lint`, `idx:fn`, `idx:file`, `idx:security`, `idx:env_read`, `idx:guide_prose`). |
| **Global-`HEAD` invalidation & blind 16-crate mutation restarts** (`mutation_qualification.py` running Mutastic + unbatched `cargo-mutants` sequentially for 35m) | **REMOVED** | Replaced by **SQL query over `idx:mut_site` + Recursive CTE `query_affected`** → selects ONLY affected crates/sites, executes in **batched schemata** (excluding zero-kill E2E binaries), and records real `(samples, total_ns)` in `edges`. |
| **Duplicated checks across `dist.deep`, `dist.delivery`, `dist.security`** (duplicate fuzz, WASM, spelling, site, prose runs) | **REMOVED** | Each check executes **once** per affected closure; downstream stages query the hypergraph for the verified edge instead of re-running. |
| **15+ passive JSON/CSV/TXT evidence scrapers** (`release_status.prpl` reading legacy `stages.json`/`distribution.json` folders) | **REMOVED / REPLACED** | Replaced by **one unified SQLite hypergraph report** (`unified-hypergraph-report.md` & `.json`) generated from SQL queries over `nodes`/`edges`/`incidence`. |
| **Reproducible binary pair build** (`build_clean_release` × 2 + SHA-256 parity) | **STAYS (mandatory fresh, ~2m)** | Cannot be statically queried; two clean builds must prove byte-identical `prpl` binaries before packaging. |
| **Unit, Integration & E2E Tests** (`nextest`, conformance, books, Playwright, IDE, LSP) | **STAYS (outside DB, targeted by hypergraph)** | Recursive CTE selects affected crates/suites for fast-lane; full cold suite runs in `verify-full`. Every run writes `(samples, total_ns)` back into `edges`. |
| **Formal Solvers** (Z3, cvc5, Carcara Alethe, Alive2, Quint, CBMC) | **STAYS (outside DB, targeted by `idx:formal`)** | Solvers still prove every obligation mathematically; hypergraph links each solver suite (`solver:cbmc`, `solver:alive2_smt`, `solver:quint`, `solver:z3_cvc5_carcara`, `solver:prpl_smt`) to its owning crate/files so only affected proofs re-run on incremental changes. |
| **Runtime Sanitizers, Mull & Multi-Target Execution** (ASan/UBSan/TSan, Mull-16, ARM64/RISC-V QEMU, WASI p1/p2, Rootless OCI, 3-node Chaos) | **STAYS (outside DB, targeted by `idx:dep`)** | Only re-run when `runtime/`, `c_src/`, `prpl-backend-c11`, `prpl-backend-llvm`, or target crates are in `query_affected`. |
| **Benchmarks & Site Publication** (`lang-bench-360`, `verify_site_delivery.py`, `release-publish --sla 120`, live HTTPS check on `prpl.sndv.xyz`) | **STAYS (mandatory boundary gate)** | `lang-bench-360` re-runs only when the reproducible `prpl` binary SHA-256 changes; `release-publish` always pushes `main`, tags, uploads assets, deploys `gh-pages`, and verifies live HTTPS. |

---

## 5. Layer 3: Native PRPL Compiler & Language Implementation

The PRPL compiler (`crates/prpl-query` + `prpl-syntax` → `prpl-expand` → `prpl-check` → `prpl-pir` → `prpl-opt` → `prpl-backend-*` + `prpl-lsp`) uses the **exact same 3-table UUID hypergraph** natively:

1. **Index at Parse Time (`prpl-syntax`):** Every PRPL module, `fn`, `record`, `enum`, `test`, `@requires`/`@ensures` contract, branch, call, literal, and `use` import is interned with a deterministic `UUIDv5(PRPL_NODE_NS, key)` into the 3-table hypergraph.
2. **Compiler Checks as Hypergraph Queries:**
   - **Linting & Coding Guides:** PRPL Level 2/3 complexity (`<= 15`), file length (`<= 1000`), pure-function checks, and unused/shadowed bindings run as queries over the indexed PRPL hypergraph.
   - **Security & Taint (`E016`, `E035`, `E036`, `E039`):** Taint propagation (`source → call/transform → sink`), secret detection, weak crypto, and capability checks run as Recursive CTE / graph queries over the indexed PRPL hypergraph.
   - **Iterative Compilation with Early Cutoff:** Each compiler pass (`parse`, `expand`, `check`, `pir_opt`, `smt`, `codegen`) records `[pass:<name>, subject_uuid, input_uuids..., output_uuid, status:<hit|miss>]` with real `(samples, total_ns)`. Body-only edits whose expanded `type_sig` UUID is unchanged keep callers green; unchanged SMT obligations never re-invoke Z3; unchanged CGUs (`emit_sync` shared `runtime.o` + `emit_val` + `llvm` `.bc`/`.o`) relink directly.
   - **Batched Mutation & Test Selection for PRPL Programs (`prpl test --mutate`):** Queries `idx:mut_site` on the user's PRPL program hypergraph to batch-compile and test only affected PRPL mutants.
3. **WASM & Storage Guarantees:**
   - `crates/prpl-query` (`#![forbid(unsafe_code)]`) exposes a pure-Rust `QueryStore` trait with an in-memory 3-table UUID backend for `wasm32-unknown-unknown` (`prpl-wasm-web` / browser LSP) and a feature-gated native SQLite backend (`#[cfg(not(target_arch = "wasm32"))]`) at `$XDG_CACHE_HOME/prpl/hypergraph.sqlite` (never colliding with `prpl-pkg`'s `.prpl-cache/`).
   - Every cached compiler hyperedge and `cas_cache` entry binds to `sha256(std::env::current_exe())`, bypasses completely when `PRPL_NO_CACHE=1`, and preserves bitwise parity with fresh uncached builds across VM, C11, LLVM, Cranelift, and WASM-lite.
