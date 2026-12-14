# PRPL `v1.0.0-beta.1` Atomic Delivery Tasks

> **Execution rules:**
> 1. Every task targets **one subsystem / one crate boundary**, names the **exact problem** (with file/line from `review/`), states **one pinned fix** (zero "A or B" hedging), and defines a **falsifiable `Verify:` check** (positive + negative + recovery).
> 2. Every independent review finding (`Gap 01`–`Gap 38`) and every acceptance suite sub-case (`B01a`–`B23a`, 65/65) is explicitly mapped.
> 3. Tasks tagged **`[EXTERNAL-LAB]`** require physical hardware (MCU boards, GPU adapter), downloaded 1B GGUF weights, or human participants; their local automated harnesses are separated into preceding tasks so nothing is conflated.
> 4. A task may be marked `[x]` ONLY after its `Verify:` check passes against the candidate binary.

---

## Phase 1 — P0 Language Soundness, Refinements, Units, Visibility & Stdlib Parity (19 tasks)

- [ ] 1.1 **Reject invalid mutable reassignments & compound updates in `prpl-check`** (*Gap 23*; `B02a`, `B02c`)
  - **Problem:** `crates/prpl-check/src/stmt_check.rs#L162` skips declared-type and unit checks on reassignment and compound updates (`let mut x: int = 1; x = "no"`, wrong returns, and `let mut a: float<m> = 1.0<m>; a += 2.0<s>` pass `prpl check` and print wrong values on VM).
  - **Fix:** Enforce declared variable type, return type, and physical unit compatibility on `=`, `+=`, `-=`, `*=`, and `/=` across all control-flow paths including dead branches; emit `E010` (type mismatch) or `E012` (unit mismatch).
  - **Verify:** `prpl check` exits non-zero (`E010`/`E012`) on `follow/type-write`, `follow/wrong-return`, and `follow/compound-unit` from `review/probes.csv`; valid typed mutations pass `check`, VM, and C11 identically.

- [ ] 1.2 **Enforce named/aliased refinement bounds across all 8 paths** (*Gap 01*; `B02a`)
  - **Problem:** `crates/prpl-pir/src/lower/stmt.rs#L58` enforces direct `int(1, 65535)` bindings but silently bypasses named aliases (`type Port = int(1, 65535)`) in 6 of 8 paths (named `let`, mutation, parameter, return, record field, and C11 `as` cast).
  - **Fix:** Resolve type aliases to canonical refinement bounds in `prpl-check` and `prpl-pir` across direct binding, named binding, reassignment, parameter, return, record field, cross-module import, and JSON `as` cast.
  - **Verify:** Replay `probes.csv#L2-L33` (`0`, `1`, `65535`, `65536` across all 8 paths): only `1` and `65535` succeed; `0` and `65536` fail identically on `check`, VM, and C11 (and `as-alias-0`/`as-alias-65536` agree on VM and C11).

- [ ] 1.3 **Replace `double`-truncated refinement range checks with exact `int64_t` in C11** (*Gap 01*; `B02a`)
  - **Problem:** `crates/prpl-backend-c11/c_src/std_data.c#L24` casts integer bounds through IEEE-754 `double`, allowing `9007199254740993` (`2^53 + 1`) to bypass `int(0, 9007199254740992)` silently on native C11 while VM traps `F005`.
  - **Fix:** Compare integer refinement bounds in `std_data.c` and C11 codegen using exact `int64_t` comparisons (`lo <= v && v <= hi`) with zero `double` conversion.
  - **Verify:** Replay `more/int-bound` (`probes.csv#L227`): both VM and native C11 trap `F005` on `9007199254740993` and accept `9007199254740992`.

- [ ] 1.4 **Fix native C11 physical unit `+`/`-`/`+=`/`-=` arithmetic and preserve `f64` erasure** (*Gap 24*; `B02b`, `B04b`)
  - **Problem:** `crates/prpl-backend-c11/src/emit_val/expr.rs#L340` (`BinOp::Add`) and `c_src/rt_collections.c#L223` (`pv_add`) silently return integer `0` on native C11 for `6.0<m> + 2.0<m>`, `6.0<m> - 2.0<m>`, and `a += 2.0<m>` while VM returns `8.0 m` / `4.0 m` / `3.0 m`.
  - **Fix:** Implement native C11 quantity `+`, `-`, `*`, `/`, `+=`, `-=`, comparisons, and reductions matching VM exact values while erasing units to unboxed `double` inside numeric hot loops.
  - **Verify:** Replay `controls/unit+compact`, `unit+explicit`, `unit-compact`, `unit-explicit`, `sum`, `diff`, `call`, and `follow/compound-valid` (`probes.csv#L255-L263`): VM and C11 both print `8.0 m`, `4.0 m`, `3.0 m`; unlike units fail `E012`; emitted C for scalar unit loops contains zero runtime unit-tag allocations.

- [ ] 1.5 **Enforce static private visibility (`E002`), capabilities (`E015`), and taint (`E016`) before bundling/caching** (*Gap 02*; `B03a`)
  - **Problem:** `crates/prpl-cli/src/commands_build.rs#L687, #L849` flattens modules into `&bundled` before calling `run_all_static_checks`, so `pkgs/private/main.prpl` fails `prpl check` with `E002` yet executes with exit `0` under `prpl run --vm`, `prpl run`, and `prpl build`.
  - **Fix:** Execute the unified multi-module static checker (`E002`, `E015`, `E016`) on the unbundled module graph prior to bundling, cache lookup, or execution across `check`, `sec`, `run --vm`, `run`, `test`, `build`, and `lsp`.
  - **Verify:** `pkgs/private/main.prpl`, a denied-capability fixture, and a wrapped tainted input fail with `E002`/`E015`/`E016` across all 7 entry points (including warm cache); exporting the symbol / granting the capability restores exit `0`.

- [ ] 1.6 **Verify custom `@decorator` step-budget/override governance and all 16 STRIDE security controls** (*Gap 02*, *Gap 18*; `B03b`, `B03c`)
  - **Problem:** Custom decorator expansion budgets, non-overridable security policies (`E035`/`E036`/`E015`/`E016`/`E049`), and all 16 STRIDE negative policy controls require candidate-level positive, negative, and recovery verification.
  - **Fix:** Add automated candidate tests exercising every decorator in `surface.csv` at and below its required level, custom expansion step-budget overflow, unreasoned override rejection, and all 16 STRIDE/license/sanitizer/secret negative fixtures (confirming zero credential values in logs).
  - **Verify:** All 16 negative controls fail at their boundary, zero fixture secrets appear in stdout/stderr/logs, and repairing each fixture recovers exit `0`.

- [ ] 1.7 **Implement full Unicode `.upper()` / `.lower()` case folding in C11 matching VM** (*Gap 03*; `B05a`, `B06a`)
  - **Problem:** `crates/prpl-backend-c11/c_src/rt_builtins.c#L458` (`strcmp(method, "upper")`) only converts ASCII bytes (`"Straße".upper()` → `"STRAßE"`, `" Abé! ".upper()` → `" ABé! "`), disagreeing with `crates/prpl-vm/src/methods.rs#L392` (`"STRASSE"`, `" ABÉ! "`).
  - **Fix:** Embed a compact generated Unicode Full case-folding table (< 12 KiB) in `rt_builtins.c` matching Rust `str::to_uppercase`/`to_lowercase` byte-for-byte.
  - **Verify:** `"Straße".upper()`, `"ß".upper()`, `"İ".lower()`, and `" Abé! ".upper()` emit identical UTF-8 byte sequences on VM, C11, and Browser WASM; `prpl-grep` stripped binary remains `< 300 KiB`.

- [ ] 1.8 **Unify the 24-module `prpl-stdlib` catalog as a single source of truth** (*Gap 20*; `B06b`)
  - **Problem:** Stdlib counts drift across `crates/prpl-stdlib/src/catalog.rs#L694-L715` (`std_module_members` has only 19 match arms), comments (22), public guide (23), and registered modules (24); `map`, `set`, `buf`, `once`, and `pool` are missing from `std_module_members` and docs.
  - **Fix:** Drive checker lookup, LSP completions, generated stdlib docs, and dispatch coverage assertions from one canonical 24-module table in `prpl-stdlib` covering all 24 modules including `map`, `set`, `buf`, `once`, and `pool`.
  - **Verify:** Automated inventory test imports all 24 modules and asserts zero missing/extra entries across `prpl-stdlib`, `prpl-check`, `prpl-lsp` completions, and generated `guides/stdlib-reference.md`; misspelled member returns a runnable suggestion.

- [ ] 1.9 **Fix all 13 `std/bits` operations across VM and native C11** (*Gap 26*; `B06a`)
  - **Problem:** `probes.csv#L159-L168`: `bits.rotl`, `rotr`, `popcount`, `clz`, `ctz`, and `sub_borrow` return `null` on VM and fail `unsupported native C11 call`; `bits.add_carry(1, 2)` returns `{ sum: 3, carry: 0 }` on VM vs `0` on C11; `bits.not`/`shl`/`shr` must match across engines.
  - **Fix:** Implement all 13 `std/bits` operations (`and`, `or`, `xor`, `not`, `shl`, `shr`, `rotl`, `rotr`, `popcount`, `clz`, `ctz`, `add_carry`, `sub_borrow`, plus `wrap_add/sub/mul`) with identical return types and edge-case semantics in `prpl-vm` and `prpl-backend-c11`.
  - **Verify:** Paired VM == C11 test exercises all 16 `std/bits` functions on `0`, `-1`, `1`, `INT64_MAX`, `INT64_MIN`, and shift-width boundaries with 0 divergences.

- [ ] 1.10 **Fix `std/text.*` module functions in VM and C11** (*Gap 26*; `B06a`)
  - **Problem:** `probes.csv#L150-L153`: `std/text.contains`, `std/text.starts_with`, `std/text.ends_with`, and `std/text.slice` return `null` on VM and fail `unsupported native C11 call`.
  - **Fix:** Wire all four `std/text.*` module-call forms in `prpl-vm` and `prpl-backend-c11` to match their method-call equivalents identically (including UTF-8 character/byte slicing contracts).
  - **Verify:** Paired VM == C11 tests pass valid, empty, Unicode, out-of-bounds, and wrong-arity controls for all 4 `std/text.*` module functions.

- [ ] 1.11 **Fix 17 broken standalone builtins in VM and native C11** (*Gap 26*; `B06a`)
  - **Problem:** `supplement.csv` & `probes.csv`: standalone `round`, `floor`, `min`, `max`, `upper`, `lower`, `alloc_bytes`, `now`, `now_ms`, `now_ns`, `read_line`, `any`, `assume`, `range`, `open`, `create`, `close`, and `write_csv` fail C11 compilation (`undeclared prpl_fn_*` / `unsupported native C11 call`) or return `null` on VM.
  - **Fix:** Lower all 17 standalone builtins in `prpl-vm` and `prpl-backend-c11` (emitting explicit unsupported-target diagnostics only on `no_std`/`wasm32` where OS I/O is forbidden).
  - **Verify:** All 17 builtins pass paired VM == C11 valid, empty, boundary, and wrong-arity tests with 0 C11 compile errors and 0 `null` fallbacks.

- [ ] 1.12 **Fix `std/csv.{parse,write}` RFC 4180 structured row parity in VM and C11** (*Gap 26*; `B06a`)
  - **Problem:** `probes.csv#L225-L226`: `csv.parse` returns opaque `Data` on VM / raw string on C11 and fails on quoted fields (`more/csv-shape`, `more/csv-quoted`); `csv.write` returns `null` on VM and fails C11.
  - **Fix:** Implement RFC 4180 `csv.parse` (returning structured record/row lists with quoted/escaped field handling) and `csv.write` identically across `prpl-vm` and `prpl-backend-c11`.
  - **Verify:** Paired VM == C11 round-trip tests pass simple, quoted-comma, escaped-quote, empty-field, and malformed-row CSV fixtures identically.

- [ ] 1.13 **Fix `std/fs`, `std/os`, `std/probe`, and `std/mem` C11 namespace lowering & type parity** (*Gap 26*; `B06a`)
  - **Problem:** `supplement.csv`: `std/fs.{read,write,safe_path}` fail `unsupported native C11 call`; `std/os.{args,env}` and `std/probe.{bytes,steps}` fail C11 (`undeclared prpl_v_os`/`prpl_v_probe`); `std/mem.MemoryError` fails C11 (`unknown type name`) and `mem.peak`/`rss_bytes` diverge sharply.
  - **Fix:** Wire C11 module lowering for `std/fs`, `std/os`, `std/probe`, and `std/mem.MemoryError` struct generation, and align `mem.peak`/`rss_bytes` to real allocator/OS byte counts on both engines.
  - **Verify:** Paired VM == C11 tests pass `fs.read`/`write`/`safe_path` (including traversal rejection), `os.args`/`os.env`, `probe.bytes`/`steps`, and `mem.MemoryError` compilation.

- [ ] 1.14 **Fix `std/log` stderr+`trace_id` parity and `std/regex.search_files` stray C11 stdout** (*Gap 26*; `B06a`)
  - **Problem:** `std/log` writes JSON to stdout (`time: 0`, with `trace_id`) on VM vs stderr (real time, missing `trace_id`) on C11; `std/regex.search_files` prints a stray `abc\n` line to stdout on C11.
  - **Fix:** Standardize `std/log` on stderr JSON with real epoch-ms timestamp and `trace_id` on both VM and C11; remove the stray stdout write in `std/regex.search_files` C11 runtime.
  - **Verify:** Paired VM == C11 tests assert identical stderr JSON keys (`level`, `time > 0`, `trace_id`, `msg`) on `std/log` and zero stray stdout bytes on `std/regex.search_files`.

- [ ] 1.15 **Fix `std/meta.{git_rev,lock_sha256}` real build metadata and `std/testing.{mock,run}` parity** (*Gap 26*; `B06a`)
  - **Problem:** `std/meta.git_rev` returns `"dev"` and `lock_sha256` returns 64 zeros; `std/testing.mock` fails `F001` on C11; `std/testing.run` returns `.exit` while `catalog.rs#L603` documents `.code`.
  - **Fix:** Inject real git revision and workspace `prpl.lock` SHA-256 into `std/meta` at compile time; fix `testing.mock` dispatch in C11; update `catalog.rs#L603` and docs to `.exit` matching runtime.
  - **Verify:** Paired VM == C11 tests verify non-placeholder `meta.git_rev`/`lock_sha256`, passing C11 `testing.mock`, and matching `.exit` field on `testing.run`.

- [ ] 1.16 **Fix Level 3 `E018` rejections on `ring` and `board` examples** (*Gap 26*; `B06a`)
  - **Problem:** Seven `ring`/`board` probes fail `E018` at Level 3 despite being core bounded-memory primitives designed for Level 3.
  - **Fix:** Update Level 3 capability/effect typing rules in `prpl-check` for `ring` and `board` declarations and operations while preserving genuine `E018` violations.
  - **Verify:** All 7 failing `ring`/`board` probes plus `examples/07_ring_and_board.prpl` pass `prpl check --level 3`, VM, and native C11 identically; genuine `E018` negative control still fails.

- [ ] 1.17 **Reconcile all 7 failing frozen conformance fixtures to `167/167` and eliminate 12 stderr divergences** (*Gap 10*; `B01b`, `B05a`)
  - **Problem:** `scripts/run_conformance.py` passes only `160/167` (`pkgs/private/main.prpl`, `lvl_gate`, `sec_scan`, `tool_fmt_bad`, `tool_fmt_ok`, `settings_profile`, `settings_stream`), and 12 of 127 differential `run` replays differ on stderr.
  - **Fix:** Apply the pinned resolutions in `specs/compiler-frontend-and-pir/spec.md` (fix `pkgs/private` via 1.5; keep Level 1 `enum` and test a Level 2-only feature in `lvl_gate`; pin `E035` code in `sec_scan`; test `fmt --check` separately from `fmt` in `tool_fmt_*`; assert parsed OTLP spans in `settings_*`) and align VM vs C11 stderr formatting across the 12 diverging `run` fixtures.
  - **Verify:** Copy frozen fixtures to a temp dir and run `scripts/run_conformance.py` + 127-case VM vs C11 differential replay: **`167/167` pass**, `0` silent skips, `0` unexplained stdout or stderr diffs.

  - **Alpha.3 work.** Run the isolated conformance and differential suites on both delivery paths. Keep the nine native fault format differences and two scheduler formats visible. Check the streamed span tree on both engines. Track source location parity separately from semantic agreement.

- [x] 1.18 **Check type-only record parameters and generic accessors for alpha.3**
  - **Problem.** The checker erased record parameters. It accepted mismatched payloads and rejected a valid typed accessor.
  - **Fix.** Substitute ordered type arguments and check arity, kind, duplicate parameters, field access and accessor return types.
  - **Verify.** Run `cargo test --locked -p prpl-check --test record_params` and `verify_example.py` against the candidate. Confirm positive calls, `E005` controls and recovery. Replay `02b_custom_types.prpl` in VM and native modes.
  - **Evidence.** Ten checker tests and five CLI end-to-end tests passed. The two-parameter accessor printed 200 on both backends. The checker, PIR and VM now resolve declared accessors before builtins. The `read` regression exercises both engines.
  - **Compatibility.** Both CLIs checked 64 original and current examples at three levels. Only the original Level 3 jq program changed acceptance. Six invalid generic returns now produce E005. Its corrected result annotations compile. The new checker regression first produced six messages for two errors. It now reports each distinct error once.
  - **Regression checks.** Keep fixes and reproducing tests together. The same delivery script tests the source build and extracted release tools. Compare stdout, stderr contracts, exit codes, hashes and performance. Include the instrumented conformance replay in coverage. Workspace tests alone missed the 80 percent checker branch floor at 75.47 percent. Keep alpha.3 local pending full verification and review.
  - **Test reliability.** The C11 generator test hit a busy executable before startup. The initial release check then stopped on a busy matrix test image. All C11 backend suites now share the bounded startup retry. A Linux regression holds a writer open, closes it after the first busy start and verifies exit code 7. Its regression checks verify success, permanent errors and exhaustion. Test process failures never trigger a retry.
  - **Local review.** Independent CLI builds matched SHA-256 `0c2d0e7872fab7bdd9c726d23b5f5f75f9fc2cff1326f9dcc538cfeffa770d1f`. All 355 workspace tests passed. All 167 cases and 127 differential replays passed the documented contracts. The 12 stderr format differences remain visible under 1.17. Mutations exposed missing checks for numeric builtin lowering and the VM error kind. The new tests caught both. Isolated runs across 105 Rust mutations found 83 caught and 22 unviable after those fixes. Stryker reported 91.49 percent for the browser bridge. The 270 layout checks passed. Require a clean revision and fresh verification before release.


- [x] 1.19 **Preview ordered record composition in the local Web IDE**
  - **Scope.** Copy fields with spreads. Combine concrete records with `&`. Later fields replace earlier definitions.
  - **Overrides.** A required `null` field retains its key. An optional field can be absent.
  - **Omission.** `Omit<T, x | y>` skips named fields from one source. Diagnose unknown keys and composition cycles.
  - **Verification.** Exercise all forms in the browser, VM and native compiler. Check incompatible overrides and unused union aliases.
  - **Local evidence.** All 369 workspace tests and all 167 conformance fixtures passed. All 127 VM/native comparisons passed their documented contracts.
  - **Browser.** The served WASM example accepted both composition forms. The browser diagnosed invalid omissions, null overrides, and unguarded reads.
  - **Coverage.** Syntax, checker and PIR exceeded 85 percent line coverage and 80 percent branch coverage.
  - **Mutation.** Rust tests caught all 76 viable mutations. Another 31 failed to compile. The browser bridge scored 91.49 percent.
  - **Scope.** The preview composes concrete records in named, same-module declarations. Public release qualification remains separate.


---

## Phase 2 — P0 Memory Engines, Concurrency, Distributed Faults & Data Ingestion Integrity (14 tasks)

- [ ] 2.1 **Wire real `pkg.toml` + `cluster.toml` memory contracts (`E045`/`E049`) across all 6 CLI commands and backend codegen** (*Gap 29*; `B07a`, `B07b`)
  - **Problem:** `crates/prpl-cli/src/commands_core.rs#L192` passes `&BTreeMap::new()` into `check_memory_boundaries` (`crates/prpl-pkg/src/contracts.rs#L114`): `unsupported` (`fixed_slab`) and `disk` (`spill="forbid"`) exit `0` across all 6 commands; all 7 valid/invalid configs compile to the exact same binary SHA-256 (`memory.csv`); `tiny` (`1KB`) budget is unenforced at runtime.
  - **Fix:** Load and pass the full resolved package + `cluster.toml` memory contract map into `prpl-pkg::contracts` across `check`, `run --vm`, `build`, `run`, `test`, `publish`, and `profile`; emit the selected allocator (`tree`/`slab`/`fixed_slab`/`auto`) and hard runtime budget into the compiled binary's startup config.
  - **Verify:** Replay all 9 configs in `review/runtime-bench.md` across all 6 commands: valid configs produce distinct binary SHA-256s returning `2870`; `unsupported`/`disk` fail `E049` everywhere; `typo`/`missing` fail `E045` everywhere; `tiny` traps `F006` at 1 KiB; `16/64/255/256/257` B sweeps pass `fixed_slab` overflow rejection and slot reuse (`B07b`).

- [ ] 2.2 **Replace simulated allocator in `prpl profile` with observed runtime owner instrumentation** (*Gap 29*; `B07a`, `B12g`)
  - **Problem:** `crates/prpl-cli/src/commands_pkg_ops.rs#L408, #L481` runs a simulated allocator that exits `0` even on `typo`/`missing` (`E045`) and reports fabricated slot counts.
  - **Fix:** Enforce full static + memory contract checks before profiling, execute the actual compiled/VM binary with per-owner runtime allocation counters, and label output fields explicitly as `observed` (with any static upper bound separated as `estimated`).
  - **Verify:** `prpl profile --by-package` and `--slots` fail `E045`/`E049` on invalid configs and syntax errors, and their reported peak/owner bytes match actual runtime allocation events on `examples/06_memory_backends/`.

- [ ] 2.3 **Enforce pre-reload budget reservation in `runtime/c11/prpl_slab.c` and fix `ftruncate` warning** (*Gap 30*; `B07d`)
  - **Problem:** `runtime/c11/prpl_slab.c#L257` reloads a paused region before evicting cold data, doubling live memory `256 → 512` bytes past a `256`-byte budget; `prpl_slab.c#L406` ignores `ftruncate` return value under GCC.
  - **Fix:** Reserve live budget bytes via cold non-pinned eviction **before** reading a paused region back into memory; return typed `MemoryError` without partial state if headroom cannot be reclaimed; check `ftruncate` return value explicitly.
  - **Verify:** Run 100,000 alternating hot/cold pressure events under a 256-byte budget (with pinned, active, no-file, and no-spill controls): live bytes NEVER exceed `256`, payloads match unconstrained bytes, p99/p99.9 pause metrics are recorded, and GCC compiles with zero warnings under ASan/UBSan.

- [ ] 2.4 **Bound retained pages across resets in `runtime/c11/prpl_tree.c`** (*Gap 31*; `B07c`, `B07e`)
  - **Problem:** `runtime/c11/prpl_tree.c#L63, #L113` retains pages linearly across identical batch resets (`4 → 31 → 61` pages over 20 batches) with an O(pages) reset walk.
  - **Fix:** Cap the retained warm free-page pool, release excess pages via `munmap`/`free` on reset, reset active cursors in bounded time, and keep secure volatile zeroing isolated to protected allocations.
  - **Verify:** Run `10,000` consecutive equal tree batches + nested adoption/return/protected-wipe tests: retained page count plateaus after warm-up (slope `~0`), live bytes do not grow, and memory-wipe check verifies zero leaked protected bytes.

- [ ] 2.5 **Charge `mem.limit(...)` before OS/heap allocation in C11 and VM** (*Gap 11*; `B07a`)
  - **Problem:** `crates/prpl-backend-c11/src/emit_val/expr.rs#L513` (`emit_mem_limit_call`) and `c_src/rt_ops.c#L676` charge `mem.limit` *after* allocation, causing 8×–24× native RSS overruns and VM `F006` trapping only at 113 MiB for a `1<MB>` ceiling.
  - **Fix:** Check and reserve requested byte counts against the active `mem.limit` scope **before** calling `malloc`/`mmap` or allocating VM collections; roll back reservation on error and allow recovery after typed `MemoryError`.
  - **Verify:** `mem.limit(1<MB>)` traps deterministically with `F006` before RSS exceeds `2×` limit on both VM and native C11, and subsequent work in the same process succeeds after handling the error.

- [ ] 2.6 **Extend C11 `for ... cap N` to general bodies with overlap, cancellation, and bounded stream cleanup** (*Gap 11*; `B08a`, `B08b`)
  - **Problem:** `crates/prpl-backend-c11/src/emit_val/stmt.rs#L475` only parallelizes unboxed scalar calls; general bodies run sequentially without overlap, cancellation on error, or bounded generator/defer cleanup proofs.
  - **Fix:** Route general `for ... cap N` bodies onto the bounded POSIX worker thread pool with deterministic input-order output buffer, immediate cancellation of queued tasks on first error, and verified early-stop generator `defer` teardown.
  - **Verify:** Barrier-synchronized tests on `cap 1, 2, 4, 8` with delayed item 0 prove simultaneous worker overlap `<= cap`, exact input-order results, immediate cancellation on injected failure, and zero leaked handles after taking `0`, `1`, or `10` elements from a generator.

- [ ] 2.7 **Emit standard OTLP `ExportTraceServiceRequest` camelCase JSON verified by live collector** (*Gap 11*; `B09c`)
  - **Problem:** Current OTel JSONL uses snake_case fields rather than OTLP `ExportTraceServiceRequest` camelCase and lacks live collector ingestion and drop-counter verification.
  - **Fix:** Emit valid OTLP camelCase JSON (`resourceSpans`, `scopeSpans`, `traceId`, `spanId`, `parentSpanId`, `startTimeUnixNano`) over buffered non-blocking transport with explicit dropped-span counters when the collector is slow or disconnected.
  - **Verify:** Run `examples/15_otel_observability.prpl` against a live loopback OTLP receiver in off, buffered, streaming, slow, and disconnected modes: an independent OTLP validator parses every span and parent link, drop counters increment cleanly on disconnect, and application results/exit are unaffected.

- [ ] 2.8 **Propagate file-open and read I/O errors out of `read_lines` / `read_chunks`** (*Gap 27*; `B09b`, `B20b`)
  - **Problem:** `crates/prpl-backend-c11/c_src/rt_ops.c#L589` constructs an I/O error on an absent file, but the streaming loop swallows it and exits `0` with `0` bytes / `0` records (indistinguishable from an empty file).
  - **Fix:** Propagate open/read/short-read I/O errors explicitly out of `read_lines`/`read_chunks` (and child process non-zero exits) so callers receive a typed error or non-zero exit.
  - **Verify:** Running the scanner on a nonexistent file exits non-zero with a clear I/O error; running on a real 0-byte empty file exits `0` with `0` rows.

- [ ] 2.9 **Bound `@stage` RPC retries with deadlines and verify idempotent checkpoint resume** (*Gap 27*; `B09a`, `B09b`)
  - **Problem:** `crates/prpl-backend-c11/c_src/std_system.c#L774` retries endlessly per call (177 s) and `benchmarks/jq_1gb/prpl_jq.prpl#L51` substitutes zero totals on stage failure, exiting `0` with `0` rows when no worker is listening.
  - **Fix:** Enforce a configurable RPC deadline in `std_system.c`, propagate worker/transport loss as typed `StageError` (never substituting zero totals), validate checkpoint integrity, and make checkpoint resume idempotent across retries.
  - **Verify:** Negative control (TCP selected, no worker listening) fails non-zero within the configured deadline (e.g., `<= 5 s`); killing a worker mid-run before/after checkpoint acknowledgement and resuming twice across local, 2-container, and 3-node runs yields exact deduplicated partition IDs and totals.

- [ ] 2.10 **Fix RFC 8259 JSON escapes, surrogates, trailing tokens, and required fields in native C11** (*Gap 25*; `B20b`, `B21b`)
  - **Problem:** `crates/prpl-backend-c11/c_src/std_data.c#L76` copies unknown `\u` letters (losing all 8,324 matches on `check\u006fut` and corrupting `\ud83d\ude42` and escaped keys `{"\u0073":"checkout"}`); `std_data.c#L247` accepts trailing garbage (`{"s":"checkout"}x`); `emit_val_ext.rs#L130` + `rt_ops.c#L359` stringify missing required fields to `"null"`.
  - **Fix:** Implement full RFC 8259 `\uXXXX` + UTF-16 surrogate-pair decoding in values and object keys in `std_data.c`, reject trailing non-whitespace tokens after root values, and fail typed `as` casts whenever a required record field is absent.
  - **Verify:** Replay `probes.csv#L60-L65, L236` and the 100,000-row `escaped` corpus on VM and native C11: both engines return **`8,324` matches / `5,190,985` sum**, decode `🙂` and `{"\u0073":"checkout"}`, and reject `{"s":"checkout"}x` and `{}` cast to `{ s: text }`.

- [ ] 2.11 **Fix NDJSON record-boundary framing for rows > `262,145` bytes** (*Gap 25*; `B20b`, `B21b`)
  - **Problem:** `crates/prpl-backend-c11/c_src/rt_ops.c#L548` emits a partial 256 KiB chunk when no newline fits, and `benchmarks/jq_1gb/prpl_jq.prpl#L24` splits and silently drops invalid fragments (losing half the matches on `262,146` / `524,288` / `1,048,576`-byte rows).
  - **Fix:** Buffer incomplete NDJSON lines across chunk boundaries dynamically up to the configured max record ceiling (or emit an explicit record-too-large error) and handle final lines without trailing `\n`.
  - **Verify:** Feed `262,146`, `524,288`, and `1,048,576`-byte rows plus a final line without `\n` into the compiled scanner: exact oracle match (`2` matches / `502` sum on the boundary fixture), `0` silent drops, and exact reject count on malformed rows.

- [ ] 2.12 **Fix `examples/prpl_jq/main.prpl` error exits and unsupported-filter handling** (*Gap 08*; `B21a`)
  - **Problem:** `examples/prpl_jq/main.prpl#L620` exits `0` with empty output on malformed/truncated JSON (where `jq` exits `5`) and silently returns `null` with exit `0` on `.x + 1` and `.missing // "n/a"`.
  - **Fix:** Exit `5` with stderr diagnostic on malformed/truncated JSON; implement arithmetic (`.x + 1`) and alternative (`.missing // "n/a"`) filter operators matching `jq`, and exit non-zero clearly on any unsupported filter syntax (never fabricating `null`).
  - **Verify:** Malformed/truncated JSON exits `5`; `.x + 1`, `.missing // "n/a"`, and the 40-case `prpl-jq` parity suite match `jq` stdout and exit codes byte-for-byte; invalid filter syntax exits non-zero.

- [ ] 2.13 **Remove fake benchmark constants and fix binary-size & 14 MiB `jq` framing in `site/benchmarks.html`** (*Gap 14*; `B21a`, `B21b`)
  - **Problem:** `benchmarks/grep_rg/run_benchmark.sh#L211` hardcodes a fake `22,000 ms` Rust build time; binary-size numbers contradict (`165 KiB` vs `269 KB`); `site/benchmarks.html` claims `jq` OOMs under 14 MiB even though streaming `jq 1.7` passes `--memory=14m --memory-swap=14m` (`oom_kill=0`, 12.86 s vs PRPL 3.57 s).
  - **Fix:** Measure real peer build commands or remove unmeasured build columns in `run_benchmark.sh`; bind every size/timing figure in `site/benchmarks.html` to candidate binary SHA-256s; update 14 MiB copy to present verified streaming `jq` vs PRPL numbers honestly with identical output bytes.
  - **Verify:** `grep 22000 benchmarks/grep_rg/run_benchmark.sh` returns empty; 1 GiB 14 MiB cgroup run matches `77,807` matches / `34,235,025` total with `oom_kill=0` and oracle-verified output equality.
  - **Progress.** Removed the unmeasured Rust build constant from the grep runner, historical report and chart. The remaining jq and binary-size checks are open.

- [ ] 2.14 **Verify Python, Arrow, and Parquet zero-copy buffer sharing and lifetime safety** (*Gap 18*; `B20a`)
  - **Problem:** `scripts/verify_python_interop.sh` does not directly measure buffer-pointer identity after producer release across sliced, nullable, empty, and Unicode Arrow/Parquet columns (`acceptance-suite.md#L138`).
  - **Fix:** Add direct buffer-pointer identity assertions, producer-release lifetime tests, and invalid-layout rejection controls to `scripts/verify_python_interop.sh`.
  - **Verify:** `scripts/verify_python_interop.sh` passes sliced, nullable, empty, and Unicode Arrow/Parquet round-trips after producer release, rejects invalid layouts, and records measured buffer sharing vs copy counts.

---

## Phase 3 — P0 Verification, Mutation, Testing, Spelling, Workspace & Publishing Integrity (15 tasks)

- [ ] 3.1 **Implement honest 5-state proof labels (`SAMPLED` vs `PROVED`) across CLI, Browser IDE, and Playwright** (*Gap 04*; `B10e`)
  - **Problem:** `crates/prpl-wasm-web/src/lib.rs#L665` runs 32 VM trials and prints `PROVED` even on false invariants (`web/e2e_playwright.mjs#L292` asserts `PROVED`).
  - **Fix:** Introduce the 5-state enum (`PROVED`, `REFUTED`, `SAMPLED`, `UNKNOWN`, `UNMEASURED`) across CLI JSON, Browser WASM IDE, and Playwright; Browser 32-trial checks MUST label non-refuted runs `SAMPLED` (never `PROVED`) and false invariants `REFUTED` with executed counterexample; reject corrupted proof certificates.
  - **Verify:** True, false, overflow, and undecidable `prove` fixtures plus a corrupted certificate pass CLI SMT (`PROVED`/`REFUTED`/`UNKNOWN`/reject) and Browser IDE (`SAMPLED`/`REFUTED`, never `PROVED` without SMT).

- [ ] 3.2 **Require green baseline and non-zero eligible denominator in `prpl mutate`** (*Gap 04*, *Gap 38*; `B10c`)
  - **Problem:** `crates/prpl-test/src/mutate.rs#L56` scores `0` eligible mutants as `100.0%` and exits `0` even when the unmutated test suite already fails.
  - **Fix:** Run the unmutated baseline test suite first and abort non-zero if baseline fails; report `killed`, `survived`, `invalid`, `timed_out`, and `excluded` (with mandatory reason) separately; mark `0` eligible mutants `UNMEASURED` and exit non-zero.
  - **Verify:** Running `prpl mutate` on a broken baseline or a zero-mutant file exits non-zero (never `100%`); running on a seeded surviving mutant fails with exact survivor ID; fixing the test restores exit `0`.

- [ ] 3.3 **Propagate coverage and mutant kills into `testing.run("child.prpl")` subprocesses** (*Gap 38*; `B10c`, `B10f`)
  - **Problem:** `@e2e` tests launching `testing.run("child.prpl")` report `0 of 0 statements (100.0%)` coverage and `0 of 0 mutants (100.0%)` (`review/child.csv`, `review/effects.md`).
  - **Fix:** Pass active coverage-recording and mutant-ID environment instrumentation into `testing.run(...)` child invocations, merge child production coverage into the parent report, and execute child binary mutations against the E2E suite.
  - **Verify:** Replay `review/effects.md` child fixture: `prpl test --coverage` reports non-zero production statements in `child.prpl`, and `prpl mutate` kills seeded mutations inside `child.prpl` (and fails if a mutation survives).

- [ ] 3.4 **Fix `prpl test` tier validation and truthful `--vm` engine reporting** (*Gap 36*; `B10a`)
  - **Problem:** `crates/prpl-cli/src/commands_test_doc.rs#L40` runs all 3 tiers and exits `0` on `--tier bad`; `--ci --tier e2e` with `0` matches exits `0`; `#L114` unconditionally prints both VM and native backends under `--vm`.
  - **Fix:** Validate `--tier` strictly (`unit`, `integration`, `e2e`, `all`) exiting non-zero on unknown values; exit non-zero whenever a requested tier selects `0` tests; print only the actually executed engine (`VM` or `native C11`).
  - **Verify:** Replay `review/replay.md#tests-and-documentation`: `--tier bad` exits non-zero; `--tier e2e` with 0 E2E tests exits non-zero; `--vm` reports VM only; removing/restoring `f.txt` changes only the `@integration` outcome.

- [ ] 3.5 **Add `--seed`/`--count` to `prpl test --fuzz` and fail `prpl doc` on 0 doc tests** (*Gap 36*; `B10d`)
  - **Problem:** `commands_test_doc.rs#L52` hardcodes `seed=1, count=50`, and `prpl doc` exits `0` when 0 doc tests match.
  - **Fix:** Expose `--seed <u64>` and `--count <usize>` on `prpl test --fuzz` (saving minimized failing seed/input for replay) and exit non-zero in `prpl doc` when 0 doc tests exist.
  - **Verify:** `prpl test --fuzz --seed 42 --count 100` executes 100 trials and replays a saved failing seed deterministically; `prpl doc` on a file with 0 doc tests exits non-zero.

- [ ] 3.6 **Isolate snapshot-update tests in temp dirs and verify multiline snapshot check/update semantics** (*Gap 21*; `B10b`)
  - **Problem:** Workspace snapshot tests mutate tracked snapshot files inside the git working tree (`Gap 21`).
  - **Fix:** Run all snapshot-update tests inside disposable `tempdir` copies, verify check-mode drift fails without writing, and verify explicit `--update-snapshots` updates only the intended snapshot byte-for-byte.
  - **Verify:** Multiline snapshot with blank lines fails `--check` on 1-byte drift without disk writes, updates cleanly in a disposable copy, and `cargo test --workspace` leaves `git status` 100% clean.

- [ ] 3.7 **Resolve workspace root `prpl.lock` on `prpl build --frozen --offline` from any CWD** (*Gap 05*; `B12b`)
  - **Problem:** `examples/21_payments_workspace/`: `prpl lock --offline` succeeds at workspace root, yet `prpl build --frozen --offline app/main.prpl` fails `E033` looking for `app/prpl.lock` instead of walking up to the workspace lockfile.
  - **Fix:** Walk ancestor directories in `prpl-pkg` / `prpl-cli` to locate the enclosing workspace `[workspace]` manifest and `prpl.lock` identically from workspace root, member directory, and unrelated CWD.
  - **Verify:** Run `prpl build --frozen --offline app/main.prpl` from workspace root, `app/`, and `/tmp`: all three succeed offline producing net `124737`, and editing a transitive leaf fails `E033` without mutating `prpl.lock`.

- [ ] 3.8 **Verify full package resolution & governance suite (`MVS`, Git mirrors, pins, `audit`, SemVer)** (*Gap 05*; `B12a`, `B12c`, `B12d`, `B12e`, `B12f`)
  - **Problem:** Package resolution, private Git/mirror hydration, freeze/pin `W004`/`E053`, `prpl audit` `E052`/SBOM, and SemVer under-bump `E051` must be verified end-to-end through the installed candidate CLI (`acceptance-suite.md#L110-L115`).
  - **Fix:** Add packaged-CLI integration tests covering `B12a` (diamond `c 1.1`/`1.3` + dual-major `geo 1 & 2`), `B12c` (pinned Git branch/tag/subfolder/mirror + offline cache + redacted creds), `B12d` (freeze `tls@1` `1.4.2`, `W004`, `E053`), `B12e` (denied/unlicensed transitive `E052` + scoped exception + SBOM edge parity), and `B12f` (SemVer `E051` under-bump + clean rollback).
  - **Verify:** All five suites pass positive, negative, and recovery steps using the packaged `prpl` binary with zero leaked credentials.

- [ ] 3.9 **Fix `prpl init` starter scaffold for immediate test coverage and publishability** (*Gap 06*; `B10c`, `B12g`)
  - **Problem:** `crates/prpl-cli/src/commands_dev.rs#L204` generates `pkg.toml` without `[[package.authors]]` (`E050`) and duplicates `fn greet` in both `main.prpl` and `main_test.prpl` (`E054` duplicate + `0/1` production coverage).
  - **Fix:** Include `[[package.authors]]` in generated `pkg.toml`, export `greet` from `main.prpl`, and import & test `greet` from `main_test.prpl` with zero duplicated definitions.
  - **Verify:** Outside the repo checkout, `prpl init hello && cd hello && prpl check && prpl test --coverage && prpl mutate && prpl publish` succeeds with `> 0` production coverage; breaking `greet` in `main.prpl` fails `main_test.prpl`.

- [x] 3.10 **Make `prpl publish` atomic, immutable, and manifest-filtered** (*Gap 33*; `B12g`, `B12h`)
  - **Problem:** `journeys.csv#L15-L25`: failed `--require-signature` leaves `artifact.tar.gz` behind; re-publishing changed code under `0.1.0` silently overwrites the existing archive; tarballs leak stray local binary `./hello` and `./.gitignore`.
  - **Fix:** Build archives inside a temp directory using strict manifest allowlist/exclude rules (excluding compiled binaries and `.gitignore`), verify signatures **before** atomic rename into the registry path, and reject republishing modified content under an already-published version.
  - **Verify:** Failed `--require-signature` leaves zero `artifact.tar.gz` files; re-publishing modified `0.1.0` exits non-zero keeping original archive SHA-256 unchanged; valid tarball listing contains zero binaries or `.gitignore`; bumping to `0.1.1` succeeds.
  - **Alpha.2 evidence** — Both Linux builds produced CLI SHA-256 `3eb3cffb9048783439f735f0b36cf73113a0f6f793f0399be0940cbcf523a4bc`.
    `PRPL_BIN=target/repro_release_1/release/prpl python3 tests/security/test_publish.py` passed, including interrupted writes and concurrent publication.
    The release gate repeats this check with the extracted executable. This task covers the local file registry only.

- [ ] 3.11 **Make `prpl spell --fix` collision-safe across lexical and module scopes** (*Gap 34*; `B11e`)
  - **Problem:** `quality.csv#L12-L16`: `prpl spell --fix` renames `let inpt = 2` to `let input = 2` next to `let input = 1`, still passing `prpl check` and silently changing program output from `3` to `4`.
  - **Fix:** Before writing any identifier fix in `prpl-spell`, resolve all lexical and cross-module bindings in scope; if the proposed rename collides with or shadows an existing symbol, refuse atomically with zero file writes and a clear diagnostic.
  - **Verify:** Replay `collision.prpl` (`let input = 1; let inpt = 2; print(input + inpt)`), shadowed locals, exported callers, UTF-8 comments, and read-only second file: colliding fix exits non-zero preserving output `3` and file hashes; non-colliding rename succeeds and is idempotent on second pass.

- [ ] 3.12 **Share `[spell]` config between CLI and `prpl-lsp`, fail on missing paths, and calibrate dictionary** (*Gap 35*; `B11d`, `B13a`)
  - **Problem:** `crates/prpl-lsp/src/features.rs#L93, #L306` ignores `pkg.toml` `[spell]` (`dictionary_file`, `extra_words`, `ignore`, `forbidden_words`, inline suppressions); `prpl spell --check missing` exits `0`; shipped `examples/` (527 warnings) and `docs/` (159 warnings) fail `prpl spell --check` due to valid technical terms (`KiB`, `GiB`, `GoF`, `idx`, `acc`, `res`, `collector`).
  - **Fix:** Extract one shared `SpellConfig::load_for_path` used by both `prpl-cli` and `prpl-lsp` (reloading on dictionary edits); exit non-zero when any target path does not exist; calibrate built-in technical dictionary + repo `prpl.dict` so real typos fail while standard engineering terms pass cleanly.
  - **Verify:** Replay `extras/pkg.toml` (`quality.csv#L3, L37, L48-L50`): CLI and LSP report the exact same spans (flagging `user` and `performace`, allowing `calcluate`/`recieve`/`inpt`); `prpl spell --check missing` exits non-zero; `prpl spell --check examples/ docs/` exits `0`.

- [ ] 3.13 **Fix native C11 runtime fault source line numbers (`F002`/`F003`/`F005`/`F006` never `line 0`)** (*Gap 12*; `B13b`)
  - **Problem:** Native C11 runtime faults (`F002`, `F003`, `F005`) emit `(line 0)` instead of the exact `.prpl` line number (`probes.csv` `direct-0`/`direct-65536`, `review/experience.md`).
  - **Fix:** Thread `.prpl` AST/PIR source line numbers through `crates/prpl-backend-c11` into every generated runtime trap call (`pv_add`, `pv_check_range`, index bounds, division/modulo checks).
  - **Verify:** Native binaries triggering `F002`, `F003`, `F005`, and `F006` print exact `.prpl` line numbers matching `prpl run --vm` 100%.

- [ ] 3.14 **Fix missing-file & `E030` CLI diagnostics, reconcile `config`/`diag` commands, and align conflicting guides** (*Gap 12*; `B01a`, `B11a`, `B11b`, `B11c`, `B14a`)
  - **Problem:** Missing source file reports `E001` (syntax error); `E030` suggests `pkg.toml` for standalone scripts; `config` and `diag` exist in `main.rs#L62-L63` dispatch without matching `--help`/`man`/completions; `docs/guides/targets-and-os.md` omits `--level 3` on GPU command and units/DAP docs conflict.
  - **Fix:** Emit a dedicated file-not-found diagnostic distinct from `E001`; tailor `E030` hints for standalone scripts; document and complete `config` and `diag` across `--help`, `man/prpl.1`, and Bash/Zsh/Fish/PowerShell completions; fix `targets-and-os.md`, unit-level docs, and DAP docs.
  - **Verify:** `prpl check nonexistent.prpl` does not emit `E001`; CLI command inventory matches `--help`/`man`/completions 100%; REPL state recovery (`B11b`) and `E003`/canonical `fmt`/AST/`shake`/`sec`/`sig` (`B01a`, `B11c`) pass.

- [ ] 3.15 **Freeze WASM/test inventories and bind release-gate stages to the packaged binary SHA-256** (*Gap 18*, *Gap 21*; `B01b`, `B14a`, `B14c`, `B23a`)
  - **Problem:** `scripts/verify_wasm_targets.sh` silently skips 4 missing fixtures (`bas_arith`, `bas_strings`, `board_cap`, `fn_closures`); `verify_deep.sh` allows empty `nextest` discovery; Stages 2–4 run debug `prpl` causing debug vs release `prpl doc --readme --check` drift; Stage 5 trusts stale benchmark JSON.
  - **Fix:** Restore/freeze all 4 missing WASM fixtures and fail hard on any missing inventory item; assert non-empty `nextest` counts; pass explicit packaged release `PRPL_BIN` (verified by SHA-256) through Stages 2–8; recompute benchmark verdicts from the candidate binary; emit a machine-readable stage manifest.
  - **Verify:** Negative controls deleting one WASM fixture or substituting a stale benchmark JSON halt `verify_release.sh` non-zero; restoring candidate inputs passes all stages cleanly with zero debug vs release README drift.

---

## Phase 4 — Real `std/http` TLS & Real `std/db` Drivers (9 tasks — *Gap 09*)

- [ ] 4.1 **Reconcile taint diagnostic to `E016` and unify `std/http` TLS config & types** (*Gap 09*, *Gap 26*; `B15a`, `B15b`)
  - **Problem:** Earlier beta deltas assigned taint to `E040`, colliding with `docs/guides/diagnostics.md` and `crates/prpl-test/src/runner.rs#L808` (`E040` = coverage, `E016` = taint); HTTP TLS config mixed PEM strings and paths; `HttpError` and `Response` fail C11 compilation (`unknown type name`).
  - **Fix:** Standardize taint on `E016` across `prpl-stdlib`, `prpl-check`, `docs/guides/diagnostics.md`, and tests; pin `http.serve_tls` config fields (`{ cert_path, key_path }` vs `{ cert_pem, key_pem }`, `max_body_bytes`, `timeout_ms`); emit `HttpError` and `Response` structs in C11.
  - **Verify:** Tainted HTTP input into a sink fails `prpl check` with `E016` (while low coverage still emits `E040`); C11 programs referencing `HttpError` and `Response` compile cleanly.

- [ ] 4.2 **Implement live HTTP/1.1 + `rustls` TLS 1.2/1.3 client & `http.serve_tls` in `prpl-vm`** (*Gap 09*; `B15a`, `B15b`)
  - **Problem:** `prpl-vm` returns synthetic `200` on `http.get` without contacting loopback servers and fails on `http.post`/`put`/`delete`/`request`.
  - **Fix:** Implement live HTTP/1.1 + `rustls` (with `webpki-roots` + custom test CA trust option) outbound `get`/`post`/`put`/`delete`/`request` (timeouts, redirect limits, headers, body caps, cancellation) and concurrent `http.serve_tls` in `prpl-vm` (guarded for `wasm32`), keeping `@unit` `E043`/`F007` mock isolation.
  - **Verify:** Loopback recording server confirms real method/headers/payload on `prpl run --vm`; untrusted cert and timeout return `HttpError` (never `200`); unmocked `@unit` test still fails `E043`/`F007`.

- [ ] 4.3 **Implement live HTTP/1.1 + conditional mbedTLS 3.x client & `http.serve_tls` in C11** (*Gap 09*, *Gap 22*; `B15a`, `B15b`)
  - **Problem:** `crates/prpl-backend-c11/c_src/std_system.c#L234-L256` (`pv_std_http`) hardcodes synthetic `200 ok` on `http.get` and rejects `http.post`/`put`/`delete`/`request`.
  - **Fix:** Remove synthetic stub; implement live HTTP/1.1 + vendored **mbedTLS 3.x** (Apache-2.0, TLS 1.2 + TLS 1.3) compiled and linked **only** when the module imports `std/http`, matching `prpl-vm` response shape, timeout, redirect, and error semantics.
  - **Verify:** Paired loopback HTTP & HTTPS tests match `prpl-vm` byte-for-byte; `nm` on compiled `examples/01_hello.prpl` and `prpl-grep` shows zero `mbedtls_` symbols.

- [ ] 4.4 **Add `examples/https_client_server/` with concurrent loopback HTTPS E2E & 100% mutation gate** (*Gap 09*; `B15a`, `B15b`)
  - **Problem:** No live end-to-end HTTPS service/client verification covers concurrent load, body sweeps, malformed traffic, and ASan/LSan leak checks.
  - **Fix:** Create `examples/https_client_server/` exercising `http.serve_tls` and `http.get`/`post`/`put`/`delete`/`request`, plus E2E tests sweeping 1–32 connections, 0–1 MiB bodies, canceled connections, malformed HTTP traffic, and untrusted-cert rejection.
  - **Verify:** Independent clients match all responses on VM and native C11 under ASan/UBSan/LSan with zero socket/memory leaks, and `prpl mutate examples/https_client_server/` achieves **`100%`** mutation score.

- [ ] 4.5 **Update `std/db` signatures, `DbError`, `[capabilities] db = true`, and `E016` SQL taint gate** (*Gap 09*, *Gap 26*; `B16a`)
  - **Problem:** `std/db` lacked `db.open`/`close`/`exec`/`begin`/`commit`/`rollback` handles, conflicted on `E040` vs `E016` taint and `fs:write` vs `db = true`, and failed C11 compilation on `DbError`.
  - **Fix:** Register complete handle-based `DB_MEMBERS` and `DbError` in `prpl-stdlib` and C11; require `[capabilities] db = true` (separate from `fs:write` and `net`); enforce `E016` SQL injection taint on interpolated queries; pin typed row/null/int64/decimal/blob/duplicate-column semantics.
  - **Verify:** Missing `db = true` fails `E015`; interpolated tainted SQL fails `E016` directly and through a wrapper; `DbError` compiles on C11.

- [ ] 4.6 **Replace synthetic `std/db` stub with real embedded SQLite in VM and C11** (*Gap 09*; `B16a`)
  - **Problem:** `c_src/std_system.c#L261` (`pv_std_db`) returns synthetic `[{ id: 1 }]` without touching any database, and `db.exec` fails on VM and C11.
  - **Fix:** Back `sqlite://:memory:` and `sqlite:///path` with bundled `rusqlite` in `prpl-vm` and conditionally compiled/linked `sqlite3.c` amalgamation in `prpl-backend-c11` (linked **only** when `std/db` is imported), releasing handles cleanly on `defer db.close`.
  - **Verify:** Insert 1, 1,000, and 100,000 rows with Unicode, nulls, blobs, and bound params, roll back half a batch, exit, and verify exact persisted rows via an independent `sqlite3` client on both VM and C11 under ASan/LSan; non-DB binaries contain zero `sqlite3_` symbols.

- [ ] 4.7 **Implement PostgreSQL v3 extended-query wire protocol in VM and native C11** (*Gap 09*; `B16b`)
  - **Problem:** `std/db` has zero PostgreSQL wire-protocol implementation.
  - **Fix:** Implement pure-Rust (`prpl-vm`) and pure-C11 (`std_system.c`, reusing conditional mbedTLS 3.x for `SSLRequest` TLS upgrade) PostgreSQL v3 `Parse`/`Bind`/`Execute` parameterized queries, transactions, cancellation, and clean error surfacing with zero `libpq` dependency.
  - **Verify:** `db.open(env("PRPL_TEST_POSTGRES_URL"))` executes parameterized queries (`SELECT $1::int + $2::int AS total` → `[{ total: 42 }]`) identically on VM and C11 and surfaces `DbError` on connection loss (never fabricating rows).

- [ ] 4.8 **Add `examples/sqlite_notes_api/` and mandatory SQLite + live PostgreSQL E2E suites** (*Gap 09*; `B16a`, `B16b`)
  - **Problem:** Task 2.4 previously called live PostgreSQL optional while the SQL spec mandated it (`release.md#L50`).
  - **Fix:** Build `examples/sqlite_notes_api/` (SQLite + `http.serve` JSON REST API) and mandatory `@integration`/`@e2e` suites covering SQLite CRUD/rollback/reopen/ASan + **mandatory** live PostgreSQL (TLS, two concurrent readers, canceled statement, disconnect/reconnect recovery).
  - **Verify:** Both SQLite and live PostgreSQL suites pass on VM and native C11 with matching reference rows, clean `defer db.close`, and zero leaks under ASan/LSan.

- [x] 4.9 **Verify the alpha.3 fixed loopback server independently of general HTTP**
  - **Problem.** The benchmark needs testable route logic, strict startup and explicit bounds on its security and proof claims.
  - **Fix.** Implement the typed route and dedicated native path with offline preview, restricted framing and bounded per-client buffers.
  - **Verify.** Run `benchmarks/http_ping/verify_example.py` with the candidate, `bash scripts/verify_http_fixed.sh` and the STRIDE suite. Require three proofs, counterexamples, invalid-frame rejection and recovery. Check all 30 capped intervals above 1M/s, peak below 1 MB and two workers.
  - **Evidence.** See `benchmarks/http_ping/REVIEW.md` and `report.json`. The final local candidate passed eight wire tests, 16 STRIDE cases, five arithmetic checks in each solver and both CBMC harnesses. The capped run averaged 4,613,115 verified replies/s with a peak of 860,160 bytes.

---

## Phase 5 — Multi-OS Releases, True-State VM/Native DAP, `sndv.xyz` Registry & Compiler/Tool Speed (11 tasks)

- [ ] 5.1 **Fix `macos-aarch64` cross-build, decouple pure-CLI runtime, and make build outputs atomic** (*Gap 22*; `B17a`)
  - **Problem:** `prpl build --target macos-aarch64 examples/01_hello.prpl -o hello-mac` fails exit `3` on undeclared `strncasecmp` in HTTP header code (even for a hello program!) and leaves a `0`-byte `hello-mac` file; target name conflicts between `macos-aarch64` and `macos-arm64`.
  - **Fix:** Decouple HTTP runtime compilation from non-HTTP programs, include `<strings.h>` / portable case-insensitive header compare, map `macos-aarch64` and `macos-arm64` identically across CLI/installer/docs, and write outputs to a temp file renamed atomically only after link success.
  - **Verify:** `prpl build --target macos-aarch64 examples/01_hello.prpl -o hello-mac` succeeds emitting a valid Mach-O binary with zero HTTP/TLS/SQLite symbols; intentional compile error leaves zero output file on disk.

- [ ] 5.2 **Build 4-triple release matrix (`prpl`, `prpl-grep`, `prpl-jq`) and single-candidate SLSA provenance** (*Gap 15*, *Gap 32*; `B17a`, `B17c`)
  - **Problem:** `subjects.csv#L3`: shipped `wasm-bundle.tar.gz` SHA-256 (`52fbb20a...`) mismatches its SLSA provenance subject (`80868db8...`, stale commit `ad827d13`); release archives omitted `prpl-grep`/`prpl-jq` in primary install check; Windows/macOS/ARM64 matrix incomplete.
  - **Fix:** Extend `scripts/package_release.sh` for pinned triples `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `aarch64-apple-darwin`, and `x86_64-pc-windows-gnu`, packaging ALL 3 binaries (`prpl`, `prpl-grep`, `prpl-jq`), `LICENSE`, man page, and CycloneDX SBOM; generate `SHA256SUMS.txt` and SLSA v1 provenance **last** after all desktop and `wasm-bundle.tar.gz` archives are finalized.
  - **Verify:** Independent verification confirms every archive digest (including `wasm-bundle.tar.gz`) and candidate commit SHA match `SHA256SUMS.txt` and `*.slsa.intoto.jsonl`; negative control substituting a stale WASM bundle fails non-zero.

- [ ] 5.3 **Ship rollback-safe `install.sh` + `install.ps1` and verify clean-host, QEMU, and rootless sandbox** (*Gap 15*; `B17b`, `B17d`)
  - **Problem:** `install.sh` only installed `prpl` + man page (`journeys.csv#L3`), lacked `install.ps1` for Windows x64, and lacked interrupted-upgrade rollback verification.
  - **Fix:** Update `scripts/install.sh` (`linux-x86_64`, `linux-aarch64`, `macos-arm64`/`macos-aarch64`) and create `scripts/install.ps1` (`windows-x86_64`) to verify SHA-256, stage atomically, install all 3 binaries + man pages (supporting paths with spaces), and roll back cleanly on failure.
  - **Verify:** Clean-prefix install/upgrade/tamper-abort/rollback/uninstall tests pass on Linux x64, Linux ARM64 (`qemu-aarch64-static`: `prpl-grep` 54/54, `prpl-jq` 40/40), Windows x64, and macOS ARM64; `examples/18_rootless_container` denies undeclared writes and permits declared writes (`B17d`).

- [ ] 5.4 **Fix VM DAP pre-execution bug in `crates/prpl-lsp/src/dap.rs#L167`** (*Gap 37*; `B13b`)
  - **Problem:** `quality.csv#L44`: stopping at a line 2 breakpoint (`let beta = 32`) already displays `beta: 32`, `total: 42`, and `cfg` from lines 2–4 because `dap.rs#L167` (`run_program_with_globals`) executes the entire program before pausing.
  - **Fix:** Refactor VM DAP execution to step statement-by-statement on a live suspended VM frame, halting **before** evaluating the breakpointed line so future variables and side effects remain unexecuted until `next`/`stepIn`/`stepOut`/`continue`.
  - **Verify:** Replay `workflow-bench.md#debugging` (line 2 stop), loops, multi-file calls, exceptions, and `disconnect`: at line 2 `beta`/`total`/`cfg` are absent, stepping updates locals line-by-line, and disconnect leaves zero orphan processes.

- [ ] 5.5 **Emit C11 `#line <prpl_line> "<prpl_file>"` directives under `prpl build -g`** (*Gap 15*, *Gap 37*; `B13b`)
  - **Problem:** Compiled C11 binaries lack `.prpl`-to-C source-line mapping for DWARF debuggers.
  - **Fix:** Add `-g` / `BuildOptions.debug_info` to `prpl build` and emit accurate `#line <prpl_line> "<prpl_file>"` directives before lowered functions and statements in `crates/prpl-backend-c11`, compiling with `-g -O0`.
  - **Verify:** `prpl build -g --emit-c app.prpl` emits valid `#line` directives matching `.prpl` line numbers and produces a valid DWARF-annotated executable whose `addr2line`/`objdump -Wl` maps instructions back to `app.prpl`.

- [ ] 5.6 **Implement native DWARF debugging (`"mode": "native"`) in `prpl dap` and VS Code extension** (*Gap 15*; `B13b`)
  - **Problem:** `prpl dap` supports VM mode only and cannot debug compiled native C11 binaries.
  - **Fix:** Implement `crates/prpl-lsp/src/dap_native.rs` driving `gdb --interpreter=mi3` on Linux/Windows and `lldb-dap` on macOS ARM64 against `-g` native binaries; wire `"mode": "native"` into `editors/vscode-prpl/`.
  - **Verify:** `dap_native_e2e.rs` verifies line 2 pending state, line 12 stop, multi-file frames, loop variables, `stepIn`/`stepOut`, generated-code fault stop, and clean child termination on detach/failed launch matching VM DAP identically.

- [ ] 5.7 **Implement signed static `https://prpl.sndv.xyz/registry/` index client and publisher** (*Gap 15*, *Gap 33*; `B12h`)
  - **Problem:** `prpl-pkg` has no static registry index client, signing identity/rotation procedure, or signed index publication flow under `sndv.xyz`.
  - **Fix:** Define `registry/index/<p2>/<name>.json` schema with Ed25519/Sigstore signatures, document trusted signing identity & key rotation, implement `prpl-pkg` index client + `prpl publish --index`, and publish initial packages to `site/registry/`.
  - **Verify:** Resolve a package from a disposable signed static index with empty cache, delete producer tree, rebuild offline identically; negative controls tampering with index, archive, cached bytes, or using a revoked key all fail non-zero; rollback drill passes.

- [ ] 5.8 **Implement per-module/per-function `.o` incremental caching in `cas_cache.rs`** (*Gap 28*; `B04a`)
  - **Problem:** `crates/prpl-backend-c11/src/cas_cache.rs#L17` hashes the entire translation unit, causing a 90× rebuild cliff (`7.8 ms` unchanged → `706 ms` after editing a single constant).
  - **Fix:** Partition C11 codegen into per-module/per-function compilation units cached as `.o` files keyed on alpha-normalized PIR digests plus precompiled runtime `.a` archives, rejecting corrupted cache entries safely.
  - **Verify:** On `review/fixtures.md` matched build benchmark, single-constant edit rebuild median is **`<= 150 ms`** (down from `706 ms`), unchanged units record cache hits, corrupted cache entry triggers clean recompile, and restored edit matches a clean build byte-for-byte.

- [ ] 5.9 **Optimize `std/regex` DFA & SIMD literal prefilter for `prpl-grep`** (*Gap 28*; `B21a`)
  - **Problem:** `prpl-grep` regex throughput lags `/usr/bin/rg` by `18.8×–27.1×` (`review/comparisons.md`).
  - **Fix:** Wire SIMD literal prefix/inner-substring prefiltering ahead of the bounded Lazy DFA in `std/regex` and eliminate per-line heap allocations in `examples/prpl_grep/main.prpl` hot match loops.
  - **Verify:** `prpl-grep` passes `54/54` parity + ReDoS linear-time tests and runs within **`<= 2.0×`** of `/usr/bin/rg` median wall time on the pinned regex corpus (down from `18.8×–27.1×`) with exact matching stdout and exit status.

- [ ] 5.10 **Optimize `prpl-jq` compound filter evaluation** (*Gap 28*; `B21a`)
  - **Problem:** `prpl-jq` takes `4.865 s` vs `0.419 s` for `jq` (`11.6×` slower) on the 32 MiB compound filter corpus (`review/beta-readiness.md#L45`).
  - **Fix:** Compile parsed `prpl-jq` filter ASTs into a flat bytecode/unboxed dispatch loop with zero-copy slice extraction in `examples/prpl_jq/main.prpl` instead of repeated dynamic tree/string reallocations per record.
  - **Verify:** `prpl-jq` passes `40/40` parity + malformed-input `exit 5` tests and executes the 32 MiB compound filter within **`<= 2.0×`** of `jq` median wall time (down from `11.6×`) with identical stdout bytes.

- [ ] 5.11 **Separate VM vs LLVM in Criterion SIMD benchmarks and verify numeric/SIMD edge cases** (*Gap 28*; `B05b`)
  - **Problem:** `crates/prpl-backend-llvm/benches/tier2_simd_bench.rs` conflates VM and LLVM timings in one Criterion suite; numeric edge cases (`NaN`, `-0.0`, `INT64_MIN / -1`, stack exhaustion, unaligned SIMD tails) need systematic qualification.
  - **Fix:** Split Criterion benchmark groups cleanly into `vm_*` vs `llvm_scalar_*` vs `llvm_simd_*` and add edge-case conformance tests for `NaN`, signed zero, numeric limits, recursion stack overflow reset, unaligned data, and vector lengths `0`, `1`, `lane-1`, `lane`, `lane+1`.
  - **Verify:** Criterion outputs separate VM, scalar, and SIMD groups cleanly; all numeric/SIMD edge tests match scalar reference bits across supported targets.

---

## Phase 6 — Portal Mobile/Accessibility, Chapter 5 Repair & 9-Step Flagship Journey (7 tasks)

- [ ] 6.1 **Fix Chapter 5 CSV lesson (`@e2e` + fixture) and Playwright-test all 11 chapter IDE links** (*Gap 07*; `B14b`, `B14c`)
  - **Problem:** `docs/books_doc_test.prpl` Chapter 5 drops `@e2e` in rendered HTML so Browser IDE rejects `read("data/people.csv")` with `E043`; `web/e2e_playwright.mjs#L328` clicks only 1 of 11 chapter buttons.
  - **Fix:** Preserve `@e2e` annotation and virtual `data/people.csv` fixture in rendered Chapter 5 HTML and IDE deep-links in `scripts/build_pages.py`; expand `web/e2e_playwright.mjs` to open and run **all 11 chapter IDE links** in fresh browser sessions.
  - **Verify:** `node web/e2e_playwright.mjs` executes all 11 chapters (including Chapter 5 CSV) with exact expected outputs, exit `0`, and zero console/page errors.

- [x] 6.2 **Fix mobile horizontal overflow, buried `<h1>`, duplicate `<h1>`, and 53-Tab keyboard nav on all 45+ pages** (*Gap 13*; `B14b`)
  - **Problem:** `pages.csv` & `scripts/build_pages.py#L996`: horizontal overflow on 11/45 pages at `390 px` and 18/45 at `320 px`; stacked sidebar pushes `<h1>` to `2,090–2,388 px` on 44/45 pages; `ide/index.html` and `language/book.html` have 12 `<h1>` tags; reaching `<main>` takes **53 Tab presses**.
  - **Fix:** Add `<a class="skip-link" href="#main-content">Skip to main content</a>`; replace mobile sidebar stack with a collapsed `<details>`/drawer toggle; enforce exactly one `<h1>` per page (converting secondary headings to `<h2>`); wrap wide tables/code blocks with responsive horizontal scroll containers.
  - **Verify:** Playwright audits 100% of generated HTML pages at `320 px`, `390 px`, `1440 px`, 200% zoom, keyboard-only, and `prefers-reduced-motion`: `0` pages overflow (`scrollWidth <= clientWidth`), every page has exactly `1` `<h1>` with `h1_top <= 240 px`, and `<main>` is reached in `<= 3` Tab presses.
  - **Progress.** Local alpha.3 review with `web/test_portal.mjs` covered 45 pages at 320, 390 and 1440 px, normal and simulated 200% zoom, reduced motion and keyboard navigation. All 270 layouts passed the heading and overflow limits. Tab then Enter reached main.

- [ ] 6.3 **Make Browser IDE responsive at `320/390 px`, add loop cancellation, and exercise container IDE live** (*Gap 13*, *Gap 18*; `B14b`, `B14c`)
  - **Problem:** Browser IDE is squeezed/clipped at `390 px` (`h1_top_px = 0`), lacks live infinite-loop interruption and stale-response guarding, and Stage 7 container IDE check is check-only (`acceptance-suite.md#L180`).
  - **Fix:** Build stacked/tabbed mobile layout for `web/` preserving learner edits and focus on failed runs; run Browser VM/WASM execution in a Web Worker with `Cancel` termination and request-sequence guard; add live edit/run/cancel assertions to container IDE verification.
  - **Verify:** Playwright reads, edits, triggers an error (preserving text & focus), fixes, runs, and cancels an infinite loop at `390 px` and `1440 px`; container IDE test executes live edit/run/cancel cleanly.

- [ ] 6.4 **Author `examples/settlement_journey/` (Steps 1–9) and its independent external oracle** (*Gap 19*; `B14a`, `B22b`)
  - **Problem:** Readers must piece together syntax, packaging, JSON ingestion, rings, checkpoints, HTTPS/SQLite, DAP, and SemVer from unrelated lessons (`acceptance-suite.md#L31-L52`).
  - **Fix:** Build the 9-step evolving settlement report companion example (`examples/settlement_journey/`) separate from `examples/21_payments_workspace/` (`124737`) along with an independent pre-computed Python integer ledger & hash generator stored outside the writable output directory.
  - **Verify:** Independent oracle generates expected sums (`125200`, `125200000`, `62600000`) and sorted accepted-ID / rejected-position digests before PRPL is invoked.

- [ ] 6.5 **Wire the 9-step settlement journey into the Language Book, Browser IDE, and automated E2E verifier** (*Gap 19*; `B14a`, `B22b`)
  - **Problem:** The flagship journey must be directly teachable from the portal/IDE and verified end-to-end against every negative control and recovery step.
  - **Fix:** Add the companion walkthrough chapter to `docs/books_doc_test.prpl`, bundle Step 1 into the Browser IDE, and add an automated verifier executing all 9 steps (invalid text write, clean install, mutation test, Unicode/malformed ingest, 1,000-prefix ring, batch-500 worker kill + double resume, HTTPS + SQLite rollback + OTLP, DAP step + signed offline tamper check, SemVer `E051` under-bump + dual-major resolve).
  - **Verify:** Automated 9-step verifier passes all positive, negative, and recovery assertions matching independent oracle hashes 100%.

- [x] 6.6 **Integrate the alpha.3 HTTP replay and videos into the Performance lab**
  - **Problem.** The standalone recording diverged from the documentation style and lacked a playable portal version.
  - **Fix.** Share the portal cards, controls and stylesheet. Link the typed source and browser IDE to the same report.
  - **Verify.** Check report hashes and negative controls, site links and drift. Run `web/test_http_ping.mjs` and `web/test_portal.mjs` for playback, keyboard controls, responsive layout, IDE diagnostics and recovery.
  - **Evidence.** The final review build passed both video decodes, keyboard replay, generic type errors and recovery at three widths. All 45 pages passed at 100% and simulated 200% zoom. Site drift and broken links were zero. The full local deep gate passed with 337 tests. Public alpha.3 packaging and deployment remain pending review.

- [x] 6.7 **Replace the website video with a paused HTTP race**
  - **Problem.** The player sat below the first screen. The Levenshtein race started automatically and clipped narrow lanes.
  - **Fix.** This supersedes video publication in 6.6. Serve the report and animate measured median rates on demand. Keep social recordings local. Stack narrow Levenshtein lanes and start both races paused.
  - **Verify.** Run `node web/test_http_ping.mjs`, `node web/test_portal.mjs` and `node web/e2e_playwright.mjs`. Check local recordings separately from the website.
  - **Evidence.** Chrome showed Play on the first 320 × 568 screen. Both batch sizes passed position, crossing, keyboard and replay checks. Local portrait and landscape recordings decoded. Neither recording appears in the generated site.

---

## Phase 7 — Hardware HIL (7 MCUs + Live GPU) & External Validation (`B-PER-1`, `B-PER-2`) (8 tasks)

- [ ] 7.1 **Add board examples, linker scripts, startup stubs, and linked images for all 7 MCU presets** (*Gap 16*; `B18a`)
  - **Problem:** Only 4 board examples exist for 7 declared presets (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307`) and builds stop at relocatable `.o` files (`release.md#L85-L96`).
  - **Fix:** Ship 7 dedicated board programs under `examples/embedded_mcu/` with board linker scripts, startup stubs, and linked ELF/BIN/UF2 output under `prpl build --mcu <preset>`, reporting `.text`/`.rodata`/`.bss` sizes and verifying zero forbidden symbols.
  - **Verify:** All 7 presets build linked flashable images (`elf`/`bin`/`uf2`), `nm` confirms zero `malloc`/`free`/`open`/`socket` symbols, and ARM/RISC-V QEMU emulation passes deterministic checksums (labeled `EMULATED`).

- [ ] 7.2 **Build `scripts/hil_mcu_verify.sh` physical flashing and UART/RTT checksum capture harness** (*Gap 16*; `B18a`)
  - **Problem:** No standardized harness flashes physical boards, feeds fixed sensor sequences, resets, captures UART/RTT checksums, and separates emulation from hardware receipts.
  - **Fix:** Implement `scripts/hil_mcu_verify.sh --mcu <preset> --port <dev>` supporting `espflash`, `probe-rs`, `picotool`, and `wlink`, recording board ID, firmware SHA-256, flash/stack bytes, cycles, reset count, and UART/RTT checksum vs host arithmetic into `benchmarks/hil/mcu_<preset>.json`.
  - **Verify:** Dry-run/mock-serial self-test validates JSON receipt schema, mismatch failure detection, and explicit `BLOCKED` status when `--port` is absent.

- [ ] 7.3 **`[EXTERNAL-LAB]` Run physical MCU HIL verification across all 7 attached boards** (*Gap 16*; `B18a`)
  - **Problem:** Physical boot, peripheral timing, and real flash/stack metrics require real attached MCU hardware (`release.md#L86-L91`).
  - **Fix:** Connect each physical board (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307`), run `scripts/hil_mcu_verify.sh`, and commit verified hardware receipts under `benchmarks/hil/` (any unattached board stays explicitly `BLOCKED`, never `PASS`).
  - **Verify:** Every tested board prints its exact host-matched UART/RTT checksum across boot + reset replay with valid recorded hardware receipt.

- [ ] 7.4 **Implement live GPU compute dispatch (`wgpu` Vulkan/Metal/DX12 + CUDA PTX runner) and `scripts/hil_gpu_verify.sh`** (*Gap 16*; `B19a`)
  - **Problem:** `@gpu` only emits SPIR-V 1.3 files (`kernels_saxpy.spv`, `kernels_vec_mul.spv`) without executing on a GPU runtime; `hardware-hil-validation/spec.md` previously mixed tolerance and exact parity (`release.md#L93-L95`).
  - **Fix:** Implement `prpl run --gpu` runtime dispatch via `wgpu` (Vulkan/Metal/DX12 primary path) plus a CUDA Driver API PTX runner when `--gpu-api cuda` is requested on CUDA hosts, and ship `scripts/hil_gpu_verify.sh` testing `examples/13_gpu_kernel.prpl` and `examples/27_gpu_multi_kernel.prpl` across lengths `1`, `255`, `256`, `257`, and `1,048,577` against the CPU oracle (exact integer equality, `|gpu - cpu| <= 1e-6` float parity, NaN parity, and explicit `SOFTWARE_FALLBACK` flagging when no hardware adapter is present).
  - **Verify:** Offline test verifies unavailable-device control reports explicit error or labeled `SOFTWARE_FALLBACK` (never claiming hardware dispatch), and adapter/driver/kernel-hash/upload/kernel/readback receipt schema validates cleanly.

- [ ] 7.5 **`[EXTERNAL-LAB]` Execute `scripts/hil_gpu_verify.sh` on a physical Vulkan/Metal/CUDA GPU** (*Gap 16*; `B19a`)
  - **Problem:** Zero live physical GPU execution was measured at alpha (`release.md#L90-L91`).
  - **Fix:** Run `scripts/hil_gpu_verify.sh` on a host with a physical GPU adapter across all 5 lengths and both GPU examples, committing the verified hardware receipt under `benchmarks/hil/gpu_report.json`.
  - **Verify:** Real hardware adapter recorded (not software fallback), exact integer equality, float max error `<= 1e-6`, and readback verified across all 5 vector lengths.

- [ ] 7.6 **Upgrade `benchmarks/llm_1b/` (`B-PER-2`) harness with unseen inputs and anti-cheat grading** (*Gap 17*; `B22a`)
  - **Problem:** `benchmarks/constrained_decoding/run_benchmark.py` only ran in oracle mode against 4 template families checking single-line VM stdout, allowing constant-output solutions to cheat (`release.md#L101-L107`).
  - **Fix:** Build `benchmarks/llm_1b/run_benchmark.sh` with frozen prompts, grammar (`prpl.gbnf`), model-hash logging, fresh conversation per task, unseen input test cases + multi-function application tasks, `prpl check` + `prpl test` grading, and strict separation of first-attempt pass counts from retries.
  - **Verify:** Oracle reference solutions pass `50/50` under the new unseen-input harness; constant-output negative control fails grading; report JSON logs separate per-model schemas.

- [ ] 7.7 **`[EXTERNAL-LAB]` Run pinned `Qwen2.5-1.5B-Instruct` & `Llama-3.2-1B-Instruct` constrained-decoding study (`B-PER-2`)** (*Gap 17*; `B22a`)
  - **Problem:** Zero live 1B-model evaluations have been executed (`release.md#L101-L107`).
  - **Fix:** Run both pinned models locally via `llama.cpp` + `llguidance` + `prpl.gbnf` across all 50 tasks + unseen cases, saving every raw first output before repair into `benchmarks/llm_1b/results/report.json`.
  - **Verify:** Both models are reported separately with exact digests, tokens, latencies, and failure classes, achieving **`>= 40/50` (`>= 80%`)** first-attempt pass rate per model.

- [ ] 7.8 **`[EXTERNAL-LAB]` Execute 5-learner usability study (`B-PER-1`) after Chapter 5 & mobile fixes** (*Gap 17*; `B22b`)
  - **Problem:** `docs/studies/USABILITY_STUDY_PROTOCOL.md` has 0 of 5 completed sessions and could not run honestly while Chapter 5 was broken (`release.md#L109-L112`).
  - **Fix:** After Tasks 6.1–6.5 land, observe 5 independent learners starting from a clean browser and clean host (including an injected error and follow-up task), publish anonymized session records in `docs/guides/usability-study.md`, and retest any resulting lesson fix separately.
  - **Verify:** `>= 4/5` learners reach first working program unaided in `<= 15 min` and finish the app in `<= 120 min`; all 5 records, interventions, abandonments, clarity scores, and tracked fixes are published.

---

## Phase 8 — Single-Candidate 65-Case Acceptance Gate, Mutation/Coverage & `v1.0.0-beta.1` Release (4 tasks)

- [ ] 8.1 **Run and archive the complete 65-case acceptance suite (`B01a`–`B23a`) on one candidate SHA-256** (*Gap 18*; `B01a`–`B23a`)
  - **Problem:** Alpha checks ran piecemeal across debug/release binaries and left unmeasured gaps across the 23 workload groups (`review/verification.md`).
  - **Fix:** Execute all 65 acceptance cases (`B01a`–`B23a`) and a freshly discovered `surface.csv` (295+ entries) against the single packaged release candidate binary identified by SHA-256, saving separate positive, negative, and recovery receipts per case/engine/target.
  - **Verify:** Machine-readable candidate ledger shows **zero failed or missing mandatory rows** (never averaging failures into a percentage) and zero unexplained surface inventory diffs.

- [ ] 8.2 **Pass all coverage, mutation, linter, license, and sanitizer floors on the candidate** (*Gap 04*, *Gap 18*, *Gap 38*; `B10c`, `B23a`)
  - **Problem:** Release gates require enforced line/branch coverage, mutation floors, zero-leak sanitizers, and clean permissive dependencies.
  - **Fix:** Run and archive `llvm-cov` coverage, `cargo mutants` + Mull C11 mutation campaigns, browser mutation campaign, `prpl mutate` on beta examples, `cargo deny check`, `cargo clippy --workspace --all-targets -- -D warnings`, and ASan/UBSan/LSan on HTTP/TLS/SQLite/DWARF/C11 binaries.
  - **Verify:** Frontend/checker/PIR **`>= 85%` lines / `>= 80%` branches**; critical Rust & Mull mutations **`>= 80%`**; HTTP/HTTPS service example **`100%`**; `cargo deny`, strict `clippy`, and sanitizers all exit `0`.

  - **Alpha.3 mutation investigation.** At `1de7ddd`, stage 3 reported 55 missed, 28 caught and 22 unviable Rust mutations. With shared artifacts, two changes to `unify_generic` rebuilt the unit harness but left the integration tests linked to an earlier library. A fresh Cargo directory rebuilt both and caught both changes. Push and release checks now isolate each campaign. A regression test runs a real library mutation with an unusable inherited target directory.

- [ ] 8.3 **Run 10-pair host-noise benchmark baselines and bind all published charts to candidate hashes** (*Gap 14*, *Gap 28*; `B04a`, `B21a`, `B21b`)
  - **Problem:** Earlier benchmarks mixed historical revisions and lacked statistical noise thresholds (`acceptance-suite.md#L200-L205`).
  - **Fix:** Run 10 paired baseline repetitions per host class across `prpl-grep`, `prpl-jq`, 1 GiB 14 MiB scanner, Levenshtein, incremental compiler edits, HTTP, SQLite, and allocators; enforce `max(5%, 2 * MAD%)` regression checks and zero unbounded RSS/page slopes; regenerate `site/benchmarks.html` from candidate-bound JSON receipts.
  - **Verify:** Every published number links to the candidate binary SHA-256, reproducible command, corpus digest, and oracle-verified output equality; zero unbounded memory slopes remain.
  - **Progress.** Local HTTP slice only. See `benchmarks/http_ping/REVIEW.md` and `report.json`. The initial two runs exceeded 1M verified replies/s per interval at depth 32 but varied beyond the noise thresholds. The typed example has its own report. The reviewed replay had 60.38 percent depth-32 noise tolerance. Keep the first 5 percent depth-32 gate and 10.07 percent depth-one gate active against the raw pinned baseline too. Host repeatability, other workloads, sustained memory trends and release binding remain open.
  - **Earlier alpha.3 failure at stage 3 of 12.** Revision `58e90a635f0a8493ea1445207d79a99cb5cf8cce` passed 356 workspace tests, the deep gate, both independent builds and all 167 conformance cases. The packaged CLI passed all 16 STRIDE cases. The two paired tools matched expected output. Grep and jq median time decreased by 7.58 and 3.31 percent on this run. The independent coverage check passed after replaying conformance under instrumentation. The complete Rust diff run caught 83 mutations with 22 unviable, zero missed and zero timeouts. Its reports under `target/delivery/` passed the workspace cleanliness check. Syntax measured 92.07% lines and 83.43% branches. Checker measured 93.82% and 83.71%. PIR measured 95.59% and 85.58%.
  - **Investigation.** Preserve `benchmarks/http_ping/failed-repeat.json`. All executable hashes matched. The capped run kept two workers, 864,256 peak server bytes and at least 2,666,218 verified replies/s per interval. Depth-one throughput dropped from 182,595.5 to 126,972.5 replies/s against a 12.98% limit. The Go control dropped 30.43 percent alongside PRPL's 30.46 percent. Host effects remain unconfirmed. The comparison still rejects this result.
  - **Local recovery.** See `benchmarks/http_ping/REVIEW.md` and `recovery.json`. With identical binaries, 40 fresh trials recovered to 217,434 and 6,120,025 median PRPL replies/s at depths one and 32. The new capped test passed all intervals. The push and release paths require fresh local measurements against both baselines. Another host is optional for diagnosis. Fix any confirmed regression with tests and rerun all gates before release.
  - **Release rerun at `1de7ddd`.** The extracted CLI passed both HTTP comparisons. The two-worker capped test averaged 5,483,407 verified replies/s over 30 seconds with a peak of 978,944 bytes. The subsequent Rust mutation failure is recorded under 8.2.


- [ ] 8.4 **Bump to `1.0.0-beta.1`, regenerate E2E docs/site/WASM/videos with packaged binary, and cut release** (*Gap 18*, *Gap 21*, *Gap 32*; `B14a`–`B14c`, `B17c`, `B23a`)
  - **Problem:** Release docs, site, WASM bundle, demos, and provenance must all originate from the exact `1.0.0-beta.1` candidate binary.
  - **Fix:** Bump workspace, CLI, `std/meta`, `man/prpl.1`, and portal version to `1.0.0-beta.1`; regenerate all E2E docs (`doc_gen_e2e`, `prpl doc --readme`, `prpl doc docs/books_doc_test.prpl`) with the packaged release binary; rebuild Browser WASM + `site/`; re-record demo videos for local social use only; verify `verify_release.sh` and `publish_pages.sh --dry-run`.
  - **Verify:** Zero broken links, STE `<= 20` words/sentence, valid Mermaid diagrams, Playwright `320/390/1440 px` + 11-chapter IDE green, all archive + `wasm-bundle.tar.gz` SLSA provenance digests match, and `verify_release.sh` + `publish_pages.sh --dry-run` exit `0`.

## Alpha.4 compiler and typed file increment

- [x] Verify optional tree shaking and PIR optimization separately and together on executable builds, workspace dependencies, and IDE compilation. Compare output, faults, and emitted reachability with the default build.
- [x] Deliver typed file reading, validation and writing for CSV, PSV, TSV, JSONL, JSON, and YAML. Exercise disk and IDE virtual-file round trips, invalid input and field paths on VM and native. Include runnable documentation and the release gate.
- [x] Exercise exhaustion and recovery for tree, slab and heap with deterministic bounds. Record a reusable-block design spike covering lifetime, clearing, capacity accounting and stale references.


Local review used the native C11 compiler, the reference VM and the browser build. The six-format example passed disk round trips on both engines. Playwright opened each generated file in the IDE. External fixtures checked quoted cells, multiline records, block YAML, malformed syntax, nested records, unions and missing fields. Both engines reported `[0].readings[0].count` for the same invalid nested record. A failed tabular encoding preserved an existing output file.

A three-package workspace returned 42 with each of the four compiler flag combinations. The emitted C contained the unused dependency function only with tree shaking disabled. All combinations preserved an argument evaluation fault. The tree, slab and heap allocators each recovered from a scoped budget error. Each reported F008 under a 64 MiB process address-space limit.

The local workspace run passed 371 tests. The release compiler passed 167 conformance cases and 127 VM/native comparisons. Compatibility checked 195 original alpha.3 example and language-level combinations. Full release qualification, including the HTTP comparison and mutation gate, remains open until the complete chain passes on the review candidate.

**Release qualification is blocked by the HTTP comparison.** The local candidate CLI SHA-256 was `588cd79f78c9672843a18c5977481961ff45e70ba3fa9ed89397e87d59f813ad`. Two independent 40-trial runs used the exact alpha.3 server, load generator and reference executable bytes. Both capped runs kept two active workers throughout 30 seconds.

| Local measurement | First run | Repeat |
| --- | ---: | ---: |
| Depth-one median verified replies/s | 127,695.5 | 124,241 |
| Go control depth-one median replies/s | 62,744 | 64,123.5 |
| Depth-32 median verified replies/s | 3,305,727.5 | 3,599,146 |
| Capped average verified replies/s | 3,358,551 | 3,811,204 |
| Capped minimum one-second rate | 2,455,378 | 3,078,338 |
| Peak server cgroup bytes under the cap | 872,448 | 868,352 |

The reviewed depth-one median was 182,595.5 with a 12.98% tolerance. Both runs missed it. The original depth-32 baseline was 3,499,609.5 with a 5% tolerance. The first run also missed that threshold. The Go control dropped on both runs. The source of host variation remains unconfirmed. Keep the existing thresholds for the next local qualification run.

Local receipts are `target/delivery/http-run.OOSe0AWP-first.json`, `target/delivery/http-run.OOSe0AWP-repeat.json` and `target/delivery/alpha4-review-current.log`. The chain stopped before core coverage and release mutation testing. The 16 security regressions passed. Gitleaks found no leaks across 88 commits. A scan of the working files flagged four PEM header literals in the secret detector as one finding. All four matched the detector in the published alpha.3 source.

**Same-host retry, 14 December at 14:44 local time.** The compiler digest matched the previous attempt. Both 40-trial runs cleared the original and reviewed alpha.3 baselines at both depths. Depth-one medians recovered to 221,417.5 and 215,967.5 verified replies/s. At depth 32 the median fell from 6,165,339.5 to 5,825,155 between runs. This 5.52% drop exceeded the 5% repeat tolerance. The Go control dropped 2.19% at that depth. The server, load generator and control matched their reviewed alpha.3 executable hashes.

Both 30-second capped runs used two workers and peaked at 864,256 cgroup bytes. They averaged 6,146,281 and 5,688,517 verified replies/s. The lowest one-second rate across both runs exceeded 5.10 million. All 167 conformance cases, 127 VM/native comparisons and 16 security regressions passed. The delivery chain stopped at the repeat comparison before coverage and mutation testing. The cause of the timing variation remains unconfirmed.

The local log is `target/delivery/alpha4-retry-20261214-1444.log`. The receipts are `target/delivery/http-run.VTpRUxnB-first.json` and `target/delivery/http-run.VTpRUxnB-repeat.json`.

**Same-host cold rebuild, 14 December at 14:57 local time.** Cleanup increased free space from 85 to 240 GiB before rebuilding. Four unused PRPL images and one detached workspace volume were removed. The verified volume backup is `target/delivery/cleanup-20261214-1455/prpl_workspaces.tar.gz`. The running development container retained its CI image.

The compiler SHA-256 matched the earlier candidate. Both HTTP trials cleared the original and reviewed alpha.3 baselines. Depth-one medians were 203,579.5 and 202,148.5 verified replies/s. Depth-32 medians were 5,724,394.5 and 5,719,740. The corresponding repeat losses were 0.70% and 0.08%, each below 5%.

The 30-second capped runs averaged 5,753,601 and 5,669,239 verified replies/s with two workers. Peak cgroup memory was 983,040 and 991,232 bytes. The slowest one-second interval across the runs exceeded 5.30 million verified replies/s. Ten-second host samples showed similar median CPU temperatures in each set of trials. This comparison does not isolate a cause for earlier timing changes.

HTTP receipts are `target/delivery/http-run.YrKMfMTo-first.json` and `target/delivery/http-run.YrKMfMTo-repeat.json`. The verification log and host samples are in `target/delivery/cleanup-20261214-1455/`. All 167 conformance cases, 127 VM/native comparisons and 16 security regressions passed before coverage began.

The same delivery run passed core coverage. Syntax, checker and PIR branch coverage measured 83.72%, 83.01% and 83.23%. Browser mutation testing scored 90.34% against the 80% floor. All ten Chrome end-to-end checks passed. The Rust mutation run identified 326 candidates. Its receipts are under `target/delivery/run.YrKMfMTo-rust/mutants.out/`.

**Final result of the cold retry.** The delivery script exited 2 at the Rust mutation gate. Its unmodified baseline passed all 263 selected tests. Of 326 mutations, tests caught 205, missed 53, and 68 could not build. None timed out. Thirteen misses concerned VM data calls and six concerned VM schema validation. The complete list is in `missed.txt` beside the mutation receipts. Review the surviving changes, add regression tests for observable differences, and rerun the gate before release. The HTTP comparison passed.

**Alpha.4 mutation repair.** The new crate-level regressions cover native nested schemas, VM document validation, tabular encoding, the data module catalog, checker and PIR result types, optimizer shadowing and argument forwarding. The native and VM CLI tests pass flags, an empty argument and a second literal delimiter through the program entry point. The repair also makes the checker reject incompatible forwarded results for integer returns. The first workspace run passed all 383 tests. Strict workspace Clippy passed after sharing the argument collection between both backends. The browser WASM and local site rebuilt with 323 files and zero broken links. Release qualification still requires fresh mutation and delivery receipts.

**Account import demonstration for alpha.4.** Exercise composed account types against external JSON, bounded scalars, cross-field checks, generic receipts, defaults and nested validation errors. The local IDE exposes Run and Test. The delivery script runs the native and VM suites, checks a changed seat bound and requires both Z3 obligations.

The expanded demo exposed two checker issues. Fallible functions can now forward compatible list casts, and optional record fields remain covariant through generic payloads. Native union validation now reports the path of the unmatched value and the same error message as the VM. Regression tests cover the original failures. All 385 workspace tests and strict Clippy passed. The six account tests passed natively, on both VM memory backends and in the browser. The browser test changed the seat bound, observed a failed test, restored the source and confirmed recovery. Z3 discharged the generic integer receipt and access-window order obligations. The local delivery candidate digest is `223b1101a2b37575aaf2c2c8380d1dedfe9822ca7bd7b13077d65f799dd850c7`.

The first expanded-demo campaign caught 264 of 265 buildable Rust mutations. The other 68 could not build. The surviving change inverted the VM sandbox environment setting. A CLI regression now checks enabled, disabled and unset values with a synthetic label. The next delivery run produced the same compiler digest. During overlapping builds, one workspace run failed the existing 40 ns/span C runtime timing assertion. Keep the threshold and rerun the workspace tests separately after delivery verification.

**Local review verification.** The complete delivery script exited 0 for candidate `223b1101a2b37575aaf2c2c8380d1dedfe9822ca7bd7b13077d65f799dd850c7`. The final mutation report at `target/delivery/run.rNXxOvYE-rust/mutants.out/outcomes.json` records 265 caught, 68 unviable, zero missed and zero timeouts. Core coverage, browser mutation (90.34%), all ten Chrome E2E steps, all 167 conformance cases, 127 VM/native comparisons and 16 security regressions passed. The two-worker capped HTTP runs averaged 5,710,292 and 5,685,363 verified replies/s over 30 seconds. Cgroup peaks were 987,136 and 974,848 bytes. Receipts are `target/delivery/http-run.rNXxOvYE-{first,repeat}.json`. A separate final workspace run passed all 386 tests, including the C runtime timing assertion with its original threshold. The alpha.4 changes are local for review.

**Live type feedback review for alpha.4.** The WASM language server accepted an out-of-range literal and a text value for a named integer range. Checked record declarations also lost their field types. The earlier account browser test ran the program after editing and missed these failures. Regression checks now cover the packaged CLI, native LSP notifications, and live Monaco markers and Problems rows before Run. Member completion queries the checker at the edited expression, including narrowed unions and nested generic records. Each editor model owns its pending document change.

**Account email review.** The previous email contact accepted any text. The account and contact now share a named text type with inclusive 6–254 Unicode scalar limits, an ASCII regex and separate messages. Annotated text and record literals report errors while editing. Checked casts handle imported data at runtime. Tests cover both endpoints, length and format failures, nested paths and correction in Monaco. The existing regex module groups matching and file search, so its example manifest declares read access.

The local pre-push check exposed a compatibility regression in the bundled jq tool. Registering a partially resolved recursive JSON alias changed how its generic comparisons were checked. The scalar-alias change now leaves compound recursion with the existing checker. A regression test checks the actual jq source. The earlier delivery receipt predates these fixes.

The next verification passed 393 workspace tests, all 195 previous example/level checks and the runtime formal gate. Frozen conformance then exposed two regressions. A computed integer must reach the existing inline range check and raise F005 at runtime. Checked records with value parameters must bind a function's currency argument across inputs and its return. Added checker regressions for both contracts, including mixed currencies. The frozen fixtures and their expected results remain intact.

Candidate `b1c6e75` passed 396 workspace tests, all 167 conformance cases, 127 native/VM comparisons and all 16 security regressions. Both 30-second HTTP runs passed. They averaged 5,187,387 and 5,742,294 verified replies/s, with cgroup peaks of 987,136 and 831,488 bytes. Core coverage, browser mutation and Chrome E2E passed, including live email diagnostics. A retained alpha.3 archive matched the pinned public SHA-256 after DNS prevented a download.

The Rust gate then caught 356 mutations, missed two and could not build 78. Its report is `target/delivery/run.7ioJNcf8-rust/mutants.out/outcomes.json`. New tests distinguish a generic parameter from a same-named outer refinement and check an empty AST text literal. A fresh delivery campaign must verify them.

**Account type and IDE verification, 14 December.** The full local pre-push hook passed on clean commit `3a4d22a`. All 398 workspace tests, 195 alpha.3 compatibility checks, 167 conformance cases, 127 native/VM comparisons and 16 security regressions passed. The native LSP and browser verified the custom email errors on the edited field and their removal after a correction. All ten Chrome end-to-end checks passed. Browser mutation testing scored 90.34%. Rust tests caught all 358 buildable mutations, including both earlier misses. Another 78 mutations could not build. None timed out.

Both two-worker HTTP runs lasted 30 seconds. They averaged 5,707,372 and 5,669,827 verified replies/s with peak cgroup memory of 995,328 and 974,848 bytes. Gitleaks scanned 93 commits across local refs and found no leaks. The hook log is `target/delivery/alpha4-types-3a4d22a.log`. Mutation receipts are in `target/delivery/run.7clCKQV5-rust/mutants.out/`. This qualifies the local source for alpha.4 review. Publication remains pending.
