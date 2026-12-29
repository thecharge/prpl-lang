## Context

Measured on the local release host (AMD Ryzen 7 PRO 8840HS: 8 physical cores / 16 SMT threads ≈ 11 effective physical cores, 58 GiB RAM, 29 GiB free `/dev/shm`):

- Unbounded 11-way parallel fan-out in `prpl-task` (`build_parallel_deps_cmd`) caused 3x–21x contention blowups (`43.0 min` wall time, Playwright timeouts, swap pressure).
- Static 3-wave barriers idled 10+ cores waiting for stragglers (`2m + 11m + 13m = 26 min`).
- Separate `package` (331s cold) + `package-archive` (245s) triple-built `prpl-cli`.
- Internal serialism wasted >15 min across `run_conformance.py` (167 sequential cases), `runtime/embedded/*_test.prpl` (40 sequential runs), `verify_embedded_qemu.sh` (27 sequential `docker run`s), `verify_runtime_c11.sh` (10 sequential CBMC + 4 Mull-16), `check_core_coverage.py` (hardcoded 4 workers + sequential conformance replay), `tier2_benchmark.sh` (cold NVMe Criterion rebuild), and `mutate_engine.rs` (21 crates sequentially + `--confirm-catches` on NVMe).
- `preflight` ran `target/debug/prpl graph gc`, which wiped all `target/release/prpl` `run:gate` and `run:mutant` edges from SQLite because debug and release executables have different SHA-256 digests.

## Goals / Non-Goals

**Goals:**
1. **Single-hook `< 20 min` cold start (`16.5–17.7 min` projected)** covering ALL real quality, formal, security, C11/CBMC/Mull, coverage, bundled mutation, conformance, example, WASM/Playwright, embedded/GPU/cluster, reproducible packaging, and site build/drift/live checks—with zero `--no-verify` and zero waivers.
2. **Honest incremental times:** `~33s` for docs/site/scripts, `~35–125s` for runtime/security/web, `~90–115s` for leaf Rust crates, and `~3.5–5.5 min` for core Rust crates (honestly bounded by 1,432 instrumented + 1,432 uninstrumented tests + core-crate mutations on 8 physical cores).
3. **Zero standards blind spots:** All constants in `prpl-constants`, configs/thresholds in `prpl-config`, CLI/error/report formatters in `prpl-diag` / `web/messages.js`, `prpl-query` coverage `>= 85%` line / `>= 80%` branch, and `prpl graph gates` enforcing `idx:fn` CC `<= 15`, function length `<= 80`, nesting `<= 4`, env readers, vendor SHA-256 digests, and all workspace crates `forbid(unsafe_code)`.
4. **Streaming, leak-free `prpl-task`:** Replace unbounded `prpl_sbuf_t` output buffering in `std/os` with streaming stdout/stderr, bounded worker slots (`slots: N`, `PRPL_TASK_SLOTS=12`), and active `--sla` process-group termination.

**Non-Goals:**
- Claiming `< 2 min` for core compiler crate changes by silently dropping tests or coverage.
- Re-introducing external Python DAG/receipt/stage-cache orchestration (`release_graph.py`, `stage_cache.py`, `hypergraph_db.py`) or manual CSV ledgers (`readers.csv`, `reviewed_pages.csv`).

## Decisions

### 1. Dynamic 12-Slot LPT Scheduler & Disjoint Target Dirs
- Add `slots: N` to `Taskfile.yml` tasks and implement a 12-slot Longest-Processing-Time-first scheduler in `examples/prpl_task/main.prpl` (`PRPL_TASK_SLOTS=12`, leaving 4 SMT threads for kernel/Docker/I/O).
- Assign disjoint `CARGO_TARGET_DIR`s (`target`, `/dev/shm/prpl-cov-build`, `/dev/shm/prpl-mut-{0,1,2}`, `target/tier2-bench`, `target/compiler-fuzz`) to eliminate `.cargo-lock` serialization while capping `/dev/shm` peak at `<= 20 GiB`.

### 2. Unified Single-Build Packaging & Compiler Digest Discipline
- Unify `package` + `package-archive` into one dual reproducible build in `/dev/shm` (`scripts/package_release.sh --verify dist/{{.TAG}}`, ~240s cold) and install the verified candidate binary directly to `target/release/prpl` and `target/bin/prpl-task`.
- Never run `target/debug/prpl graph gc` against the release hypergraph; bind `mut_bundle:<crate>` and `run:mutant` to `(crate_closure_digest, rustc_version)` and bind compiler-dependent `run:gate` edges to `target/release/prpl` SHA-256.

### 3. Cold-Start `< 20 min` Budget (Verified Math on 8 Cores / 12 Slots)
| Phase | Wall Time (Cold) | Notes |
|---|---:|---|
| Unified `package` + `package-archive` (dual `/dev/shm` build + 5 tarballs + SBOM/SLSA + Docker clean-host) | **240 s (4.0m)** | Eliminates triple `prpl-cli` build (-331s). |
| `preflight` (reusing verified release `prpl`: `graph index` + `graph gates` + `spell` + `prpl-task test`) | **15 s (0.25m)** | No separate debug `prpl-cli` compile. |
| All 11+ real quality gates on 12-slot LPT schedule (`gate-coverage` 330s ‖ `gate-rust` 225s → `gate-mutations` 380s ‖ `gate-wasm-browser` 125s + `gate-conformance-examples` 180s + `gate-formal` 40s + `gate-security` 30s + `gate-runtime-c11` 75s + `gate-embedded-gpu-cluster` 70s + `gate-standards` 22s + `gate-docs-site` 5s) | **710–780 s (11.8–13.0m)** | 7,345 slot-s / 12 slots = 612s lower bound; 710s nominal + 10% margin. |
| `site-build` + `site-verify` + `git push` + GitHub Release upload + `publish_pages.sh --allow-pages-worktree` + `verify_live_pages.py` | **25 s (0.4m)** | Zero `--no-verify`; `.githooks/pre-push` sees all gates `[UP-TO-DATE]` in SQLite. |
| **TOTAL COLD START (Single Hook)** | **990–1,060 s (16.5–17.7m)** | **2.3–3.5 min headroom under 20m hard SLA.** |

### 4. Streaming `std/os` & Active `--sla` Enforcement
- Add streaming process execution (`os.run_stream` or `stream: true` option) in `crates/prpl-vm/src/builtins_rt/std_calls.rs` and `crates/prpl-backend-c11/c_src/std_system.c`, lifting the 256-arg cap, capturing/streaming both stdout and stderr without unbounded heap buffers, and adding process-group timeout/kill so `--sla <secs>` actively preempts hung tasks.

### 5. Embedded Hypergraph & Standards Enforcement Closure
- Split `crates/prpl-query/src/sqlite_store.rs` (`store.rs`, `queries.rs`, `cache.rs`, `gc.rs`), `repo_index.rs` (`walker.rs`, `metrics.rs`, `gates.rs`), and `mutate_engine.rs` (`discover.rs`, `runner.rs`, `report.rs`).
- Move all shared constants/paths/thresholds/exit codes into `prpl-constants` and `prpl-config`, and all CLI/violation formatters into `prpl-diag`.
- Enforce `idx:fn` CC `<= 15`, `fnlen_bucket:over_80`, `nesting_bucket:over_4`, `idx:env_read` (migrating reviewed readers into `tooling/standards/ownership.toml` / hypergraph), vendor SHA-256 verification (`scope` key), and workspace-wide `forbid(unsafe_code)` inside `prpl graph gates`.
- Wire `QueryDb` SQLite hydration (`input_digest` + CAS `blob:<sha256>` payload) into `prpl-backend-smt` and compiler passes (`eval_expand`, `eval_type_sig`, `eval_type_body`, `eval_pir_fn`, `eval_opt_fn`, `eval_cgu`), and wire `prpl-pir/src/schemata.rs` into `prpl-test/src/mutate.rs`.

### 6. Fast Site (`release-site`) and Hypergraph-Scoped Hotfix (`release-hotfix`) Workflows
- **`prpl-task release-site --sla 120` (~35–45s):** Verifies via `prpl graph affected` that no `crates/` or `runtime/` files changed (all compiler/runtime gates stay `[UP-TO-DATE]` in SQLite), rebuilds `site/` (`generate_web_bundle_data.py` + `build_pages.py`), runs `gate-docs-site` + `gate-standards` (+ `gate-wasm-browser` if `web/` changed), pushes `origin/main` through `.githooks/pre-push` (instant SQLite hits), runs `scripts/publish_pages.sh --allow-pages-worktree`, and verifies live `https://prpl.sndv.xyz/` via `verify_live_pages.py`.
- **`prpl-task release-hotfix --sla 300` (~2–5 min):** Queries `prpl graph affected` for the exact transitive dirty crates/gates since `origin/main`, runs ONLY dirty crate `nextest` + dirty `mut_bundle:<crate>` + `gate-standards` + `gate-security` + unified `package-archive` (reusing unaffected SQLite gate receipts, zero `--no-verify`), pushes `origin/main` + tag + GitHub Release + `publish_pages.sh --allow-pages-worktree` + `verify_live_pages.py`. Fail-closed: if `prpl graph affected` hits core compiler crates or `runtime/c11/`, it automatically expands to include `gate-coverage`, `gate-conformance-examples`, and `gate-runtime-c11`.

### 7. Safe Explicit Infinite Loops, Strict IEEE-754 Parity & Stripped WASM
- **Checker (`crates/prpl-check/src/`):**
  - `stmt_check.rs:307` and `soundness/expr.rs:659`: type-check `ForKind::While(cond)` and enforce `Ty::Bool` (matching `if cond`).
  - `compliance/gpu.rs:212-223`: reject `ForKind::Forever` inside `@gpu` kernels with `E022`.
  - `memory.rs:351-435`: extend `E046` (`spill = "none"`) to cover `ForKind::While` and `ForKind::Forever` unless statically proved $O(1)$-rewinding per iteration or wrapped in `mem.limit(...)`, and expand `W003` beyond `Expr::List` to record literals and allocating calls.
- **VM (`crates/prpl-vm/src/` & `crates/prpl-cli/src/commands_build.rs`):**
  - `commands_build.rs:823-843`: set `max_steps: u64::MAX` for normal `prpl run` (matching `SPEC.md:487`), keeping finite `max_steps` for `prpl mutate` and `test_deadline` (`--timeout-ms`) for `prpl test`.
  - `eval/stmt.rs:682-702`: wrap each iteration of `eval_for_while` and `eval_for_forever` in `push_mem_scope()` / `pop_mem_scope(kept)` (matching `run_for_round`).
- **C11 & Embedded Emitters (`crates/prpl-backend-c11/src/`):**
  - `emit_val/helpers.rs:124-230` & `emit_val/stmt/rewind.rs`: stop silently disabling per-iteration arena rewind on `defer`/`return`/`extern fn`/`AssignTarget`; run iteration `defer`s before `prpl_arena_rewind(lmark)`, promote `return` values to the caller's scope (`S-MEM-6`), and emit a scratch-arena rewind mark under `PRPL_EMBEDDED_NO_STD`.
  - `emit_coro.rs:417-447`: allocate a per-iteration child arena/scope frame in `emit_while` / `emit_forever` and rewind it on back-edge so async/server `for { ... }` loops run in $O(1)$ memory.
- **WASM-Lite, SMT & Cranelift:**
  - `crates/prpl-backend-wasm-lite/src/lib.rs:25,239-249`: treat `fuel <= 0` as unbounded for server/event loops while keeping `DEFAULT_FUEL = 1_000_000` for sandboxed/mutation execution, plus cooperative shutdown check (`os.stopping()`).
  - `crates/prpl-backend-smt/src/lower_pir.rs:207-229`: lower `PirStmt::Forever` via `exec_while(&PirExpr::Bool(true), ...)` and implement `PirStmt::Skip` / `PirStmt::Stop` path-condition merging so `for { ... }` with `stop` returns `PROVED` within `@bound(n)` or `BOUNDED` (never `UNKNOWN`).
  - `crates/prpl-backend-cranelift/src/clif_compiler.rs`: lower `PirStmt::Forever`, `Skip`, and `Stop` to match C11/VM.
- **Strict IEEE-754 Float Parity & Deterministic Stripped WASM:**
  - `crates/prpl-backend-c11/src/cross.rs` & `crates/prpl-backend-llvm/src/lib.rs`: pass `-ffp-contract=off` by default so native C11/LLVM matches VM and WASM bit-for-bit on 200k+ iterative float loops (allowing hardware FMA only when explicitly opted in via `--optimize` / explicit `fma`).
  - `crates/prpl-backend-llvm/src/lib.rs:230-265`: pass `-Os`, `-Wl,--strip-all`, and `-ffile-prefix-map=<tmp>=/prpl` to `zig cc` for WASM targets so `.wasm` binaries are smaller and byte-identical across builds/paths.

### 8. O(1) List Lookup, Level 3 Soundness, C11 Parity, Loop Memory & Browser Proof Honesty
- **O(1) VM & C11 List Lookups:**
  - **VM (`crates/prpl-vm/src/value.rs:95`, `eval/pattern.rs:139-141`, `eval/expr.rs:297-327,416-435,468-484,625-653`):** Convert `Value::List(Vec<Value>)` to CoW `Value::List(Arc<Vec<Value>>)` (using `Arc::make_mut` on mutation, matching `InputList`/`FloatList`) so all non-mutating reads, indexing (`xs[0]`, `xs[i % n]`, `xs[-1]`, `m[i][j]`, `obj.xs[i]`), `xs.len`/`first`/`last`/`is_empty`, `xs.get(i)`, and `len(xs)` run in $O(1)$.
  - **C11 (`crates/prpl-backend-c11/c_src/rt_collections.c:766-862`, `std_search.c:303,323,371`, `std_sort.c:870`):** Compact-packed `<64`-bit integer lists (`PRPL_PACK_I8`/`I16`/`I32`) fail `pv_list_wide(l)`, causing `prpl_uvec_i64_from_pv` to copy all $n$ elements on every `std/search` lookup (`7,745 ns` vs `~77 ns` at 8,000 items). Perform `search.*` directly over `pv_at` / packing-specialized inline reads in $O(\log n)$ with zero allocation, eliminate repeated $O(n)$ re-unpacking in `prpl_uvec_*_from_pv`, and fix `prpl_sort_classify_pv` (`std_sort.c:870`) to check `l->packing` before the `l->integers`/`l->packed` union.
- **Level 3 Optional-Record/Scalar Soundness & C11 Checked Unboxing:**
  - **Checker (`crates/prpl-check/src/soundness/expr.rs:444-476,884-914`, `indexed.rs:375-404`):** Propagate `SoundTy::Optional(inner)` -> `SoundTy::Optional(field_ty)` in `resolve_field`, `record_index`, and `resolve_indexed_type` (and preserve `SoundTy::Null`), so `let n: int = r.x`, `inc(r.x)`, `return r.x`, and `r[\`x\`]` all fail with `E005` while `r.x or 0`, `let n: int? = r.x`, and narrowed `if r != null { inc(r.x) }` continue to work (and flow facts expire across mutations/calls). In `resolve_field`, match known scalars (`Int`, `Float`, `Text`, `Bool`, `Decimal`, `Null`, `Void`) against the verified built-in property catalog and reject unknown members (`(1).foo`, `null.x`) with `E005`.
  - **C11 `PV_NULL` Indexing & Checked Unboxing (`crates/prpl-backend-c11/c_src/rt_ops.c:23-30`, `src/emit_val/unboxed/algo.rs:291-303`, `mutable.rs:146,177`):** Add `if (base.tag == PV_NULL) return pv_null();` in `pv_index_slow` (zero overhead on the `PV_LIST` fast path in `pv_index`) so `r[\`x\`] or 0` on `r == null` returns `0` identically on VM and C11. Replace `unbox_argument`'s silent `(arg.tag == PV_INT ? arg.as.i : 0)` coercion with checked `pv_unbox_i64`/`pv_unbox_f64`/`pv_unbox_bool`/`pv_unbox_text`/checked list helpers that fault `F003` on tag mismatch, matching VM semantics.
- **VM Streaming Generator Managed-Memory Parity (`crates/prpl-vm/src/eval/stmt.rs:19-23,531-535`):**
  - Skip `is_range_copy`'s upfront `check_collection` when `self.stream_consumer.as_ref().is_some_and(|c| c.for_loop.is_some())`, and when materializing a stream pipeline (`numbers(1000000000) |> take(5) |> collect()`), cap `count = count.min(*remaining)` across `StreamStage::Take` stages in `self.stream_consumer` — preserving upfront comprehension budget checks (`let xs = for i in 0..10000 { yield i }`) while restoring $O(1)$ streaming memory parity with C11.
- **C11 Duplicate `let _ =` Discard Emission (`crates/prpl-backend-c11/src/emit_sync.rs:405-414`, `emit_val/unboxed.rs:260-270,723-755`):**
  - `Slots::bind` skips `"_"`, so two `let _ = ...` lines in the same loop or block emit duplicate `prpl_v__` / `prpl_uv__` C declarations (`error: redefinition of 'prpl_v__'`). Emit `(void)(expr);` without declaring a C variable when `name == "_"` in `emit_sync.rs`, `emit_val/unboxed.rs` (also allowing `UTy::Void` discard and skipping `env.insert("_")`), `emit_val/stmt.rs`, `dot_pair.rs`, and `emit_coro.rs`.
- **`map.set` Loop $O(1)$ Memory Retention (`crates/prpl-backend-c11/src/emit_val/helpers.rs:159-187`, `stmt.rs:742-787`, `c_src/promote.c:5-14`, `crates/prpl-vm/src/eval/collection_update.rs:266-294`):**
  - `OuterMutation::expr` exempts `board.*`/`queue.*` but rejects `map.set`, disabling loop arena rewind so 2M formatted-key updates retain `2,000,000 × 64 B = 128 MB` (`1,954` `mmap`-rounded 68 KiB pages = `129.76 MiB` ≈ `133 MB` RSS). Add safe mark-advancing loop rewind (`CarryKind::Map`, without triggering `pv_share` COW clones) that rewinds on in-place existing-key scalar overwrites and advances the mark only on new key insertions (or uses per-entry `prpl_owner` for overwritten heap values); preserve `r->map` in `prpl_promote_record`; and fix VM `collection_update.rs:266-294` to subtract `old_size` on existing-key overwrites so `mem.used()` stays $O(|m|)$.
- **Browser `prpl prove` Honest Status (`crates/prpl-wasm-web/src/lib.rs:713-789`, `tests.rs`, `web/e2e_playwright.mjs`, `web/test_builtin_runtime.mjs`):**
  - Stop labeling 32 bounded random browser trials as `PROVED` / incrementing `"proved"`. Emit `BOUNDED_PASS`, `"proof_kind": "bounded_sampling"`, `"sampled_pass": sampled_pass`, and `"proved": 0`, update Rust + Playwright + JS runtime tests, and rebuild `web/pkg/`.

## Risks / Trade-offs

- **RAM / `/dev/shm` ceiling:** 7.9 GiB swap is already in use on this host; concurrent `/dev/shm` Cargo builds must be capped to `<= 20 GiB` total and cleaned via RAII/`trap` on exit.
- **Restoring 123 hook tests + 44 `.mjs` tests:** Group fast tests into parallel batched runners (single `pytest`/`unittest` or `node --test` process instead of 167 separate process spawns) so total added wall time stays under ~30s while restoring 100% of real regression coverage; delete only dead meta-tests for intentionally retired scripts.
