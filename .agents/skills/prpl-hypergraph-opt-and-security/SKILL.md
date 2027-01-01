---
name: prpl-hypergraph-opt-and-security
description: Use PRPL hypergraph views, adapters, and policy packs for polyglot performance optimization and security audits.
---

## Trigger

Load when auditing PRPL or external polyglot repositories for performance bottlenecks, algorithmic hotspots, or security and agent-skill threats.

## 1. Isolated Hypergraph Indexing

1. Never mutate `target/qualification/prpl-hypergraph.sqlite` during external audits.
2. Always write audit databases to `--db /tmp/<repo>-hypergraph.sqlite`.
3. Use built-in indexers for PRPL, Rust, C11, Python, JS, TS, Shell, TOML, and YAML files.
4. Enable `--allow-adapters --adapter-dir <dir>` for Go, Java, Kotlin, Swift, or custom languages.
5. Pass `adapters/skill_security.toml` to index `SKILL.md` threat nodes alongside repository code.

```sh
(cd /tmp/<repo>-audit && target/debug/prpl graph index \
  --db /tmp/<repo>-hypergraph.sqlite \
  --allow-adapters --adapter-dir adapters)
```

## 2. Hypergraph Query And Hotspot Triage

1. Run `prpl graph query` against the audit database with `PRAGMA query_only = ON`.
2. Never need an external `sqlite3` binary for read-only triage queries.
3. Inspect built-in views: `v_file_hotspots`, `v_opt_candidates`, `v_clones`, `v_functions`, `v_calls`, `v_c11_sinks`, `v_stride`, and `v_skill_findings`.
4. Pass `--views adapters/views` to load index-backed `CREATE TEMP VIEW` definitions (`v_quad_loops`, `v_nested_loop_calls`, `v_lock_held_loops`, `v_leak_risks`, and `v_state_before_validate`) without recompiling `prpl`.

```sh
# 1-command index + triage for quadratic loops, 2-hop nested loops, lock-held loops, leaks, and consistency bugs
(cd /tmp/<repo>-audit && /path/to/prpl graph index \
  --db /tmp/<repo>-hypergraph.sqlite \
  --allow-adapters --adapter-dir /path/to/prpl-lang/adapters)

/path/to/prpl graph query --db /tmp/<repo>-hypergraph.sqlite \
  --views /path/to/prpl-lang/adapters/views \
  "SELECT * FROM v_quad_loops ORDER BY weight DESC LIMIT 20;"
/path/to/prpl graph query --db /tmp/<repo>-hypergraph.sqlite \
  --views /path/to/prpl-lang/adapters/views \
  "SELECT * FROM v_nested_loop_calls LIMIT 20;"
/path/to/prpl graph query --db /tmp/<repo>-hypergraph.sqlite \
  --views /path/to/prpl-lang/adapters/views \
  "SELECT * FROM v_lock_held_loops LIMIT 20;"
/path/to/prpl graph query --db /tmp/<repo>-hypergraph.sqlite \
  --views /path/to/prpl-lang/adapters/views \
  "SELECT * FROM v_leak_risks LIMIT 20;"
/path/to/prpl graph query --db /tmp/<repo>-hypergraph.sqlite \
  --views /path/to/prpl-lang/adapters/views \
  "SELECT * FROM v_state_before_validate LIMIT 20;"
```

5. External repo CWDs need absolute script paths until `crates/prpl-query/src/repo_index/adapters.rs` resolves relative args against `adapter_dir`.
   Use a temporary manifest copy in `/tmp/<repo>-adapters/` with absolute script paths when indexing outside `prpl-lang`.

## 3. Security And Agent-Skill Auditing

1. Pair `adapters/skill_security.toml` with `policies/skill-agent-security.toml` and run `prpl graph policy check`.
2. Detect BiDi and zero-width Unicode obfuscation, pipe-to-shell commands, credential exfiltration, prompt-injection overrides, and unpinned remote fetches.
3. Verify zero violations on clean skills and fail-closed halts on malicious fixtures with `prpl graph policy test --json`.

```sh
target/debug/prpl graph policy check \
  --db /tmp/<repo>-hypergraph.sqlite \
  --policy-dir policies --strict
target/debug/prpl graph policy test --json
```

## 4. Optimization Verification And Upstream Evidence Bar

1. Prototype every optimization locally inside `/tmp/<repo>-audit`.
2. Prefer framework-idiomatic caching, single consume-once maps, and no-op write guards over ad-hoc caches.
3. Verify 100% exact output and edge-case parity before measuring speedups.
4. Include a deterministic, hardware-independent complexity, fork, or read counter test alongside timing benchmarks.
5. Benchmark BEFORE versus AFTER with warmup iterations and median timings across realistic scales.
6. Verify monotonic warmup timings on JIT runtimes before recording steady-state medians.
7. Include the exact tested patch or code in every upstream optimization report or issue.
8. Include full methodology: commit SHA, toolchain, OS and CPU specs, workload, and parity check.
9. Include a self-contained reproducible benchmark script and a complete measurement table.
10. End every upstream report with the canonical `https://prpl.sndv.xyz/` PRPL-lang and HyperVec Paper attribution footer.

## 5. Mandatory Cleanup

1. Remove all `/tmp/<repo>-*` clones and temporary SQLite databases on completion.
2. Run `./scripts/clean.sh --disk && ./scripts/clean.sh --verify` before returning.
