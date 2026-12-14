# Verification ledger

[Gap register](beta-readiness.md) · [Measured workloads](workloads.md) · [Open work](release.md)

These are local observations at the reviewed revision. Separate the checked-out Rust workspace from the prebuilt alpha executable.
I ran individual checks. I did not run the complete release script, publish anything or change the gates.

The [second pass](workflow-bench.md) adds package, delivery, editor, spelling and tier checks.
The [runtime pass](runtime-bench.md) adds direct allocator, bounded ring and live HTTP comparisons.
See the [acceptance suite](acceptance-suite.md) for all proposed release checks.

## Completed checks

| Local check | Observed result and limit |
| --- | --- |
| `cargo test --workspace --locked --no-fail-fast` | 307 passed, 0 failed, 0 ignored across 96 harness summaries, including doc tests. |
| `cargo fmt --all -- --check` and `cargo clippy --workspace --locked --all-targets -- -D warnings` | Both passed. |
| `cargo deny check` | Advisory, ban, license and source checks passed. |
| `scripts/verify_baseline.sh` | 29 blocks, 20 negative tests, zero reported problems. Traceability file reported zero unmapped rules. Six subsystem tier checks passed. |
| `tests/security/run_stride_suite.py` and `tests/hooks/test_hooks.py` | All 16 regression checks passed. Hook acceptance and rejection tests passed in temporary repositories. |
| `scripts/verify_examples.sh` | 20 examples passed using the packaged CLI. See the [expanded timings](workloads.md) for later examples. |
| `scripts/verify_python_interop.sh` | Two PyO3 tests passed, including Parquet and Arrow handling. Copy counts remain unmeasured. |
| `scripts/verify_runtime_c11.sh` | Release, ASan/UBSan, TSan, MSan, ARM64 emulation, four bounded CBMC harnesses and Mull passed. Mull reported exactly 80%. |
| `scripts/verify_fuzz_smoke.sh` | 14,517 grammar iterations, zero panics, formatter idempotence and 25 generated programs matching the Python reference. Short smoke only. |
| `formal/ir-val/validate_refinement.py` | 11 positive and two negative Alive2 cases, eight dual-solver checks. Reported 2.67 seconds. |
| `formal/quint/verify_quint.py` | Three specs passed through eight steps. Reported 114.72 seconds. |
| `formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0` | Local toolchain container passed 16 of 16, including ten strict Carcara certificates. Reported 0.82 seconds. |
| `scripts/verify_wasm_targets.sh` | Eight Wasmtime and eight Chromium cases matched. Four listed fixtures were missing. |
| `scripts/verify_embedded_qemu.sh` | ARM and RISC-V object checks and emulated runs passed. Both printed `mcu_total=100 fib10=55`. |
| `scripts/verify_container_oci.sh` | Eight hardened container cases and negative write test passed. |
| `scripts/verify_tier2_simd.sh` | ARM64 NEON emulation, PGO comparison and quick Criterion run passed. |
| `python3 scripts/check_docs_standards.py` | Passed 18 Markdown documents and portal checks. |
| `node --test web/test_web.mjs` and `node web/e2e_playwright.mjs` | Six web tests and ten local browser steps passed. Public chapter replay found a separate failure. |
| [Pattern and file replay](workloads.md) | 47 programs checked and timed in both execution modes. |
| [Conformance](release.md#conformance) | 160/167 expectations passed. A separate replay matched stdout and exit codes on all 127 run cases. |

Initial runs hit read-only caches for Zig, PRPL, Cargo advisories and Docker.
An isolated home also hid the Rust toolchain from the interop demo.
I reran the affected checks with writable caches and the configured toolchain.
Both workspace runs appended snapshot bookkeeping. I removed only those two generated lines and verified the tracked diff.

## Evidence by workload

Use the [benchmark matrix](beta-benchmark.md#workload-matrix) for the full acceptance scope.
Each row gives the strongest local evidence and a specific reason to keep the group open.
No row represents complete qualification.

| Group | Evidence available | Still needed in alpha |
| --- | --- | --- |
| B01 | Grammar smoke, formatter round trips and two disputed formatter fixtures | Reconcile command modes and measure large files and incremental edits. |
| B02 | [Assignments, bounds and units](contracts.md) failed on valid and invalid programs. | Track refinements across every value boundary. Reconcile level gates. |
| B03 | [Private call](language.md#package-boundaries) rejected only by check among the tested commands | Enforce the same rules in every entry point and verify permission and taint errors. |
| B04 | [Unchanged and edited builds](comparisons.md#from-edit-to-executable) timed. Selected IR refinements checked. | Measure isolated clean builds, dependency edits, cache invalidation and optimized output. |
| B05 | [127 paired runs](release.md#conformance) and LLVM quick run. Unicode output diverged in a separate probe. | Compare every engine with independent expected output, diagnostics and numeric edge cases. |
| B06 | Checked 24 imports and [exercised 223 catalog entries](effects.md). Native failures and incorrect values remain. | Exercise each member, built-in and method with supported and rejected inputs. |
| B07 | [Allocator pressure, reset and ring](runtime-bench.md), nested limits and RSS | Measure retention, spill and cleanup per allocator and failure path. |
| B08 | Four lazy pull counts matched. [Four cap settings](comparisons.md#worker-limits-and-memory) showed no worker creation. | Establish actual overlap, backpressure, cancellation and cleanup. |
| B09 | [4,100 RPC pairs](ingestion.md#distributed-execution-and-missing-work) matched. Absent worker gave false success. | Show remote recovery and ingestion by a trace collector. |
| B10 | [False proof and empty mutation score](language.md#verification) reproduced. [Tier, mutation and snapshot controls](workflow-bench.md#test-runner-and-docs) exercised. | Fix evidence labels and run full mutation, coverage and soak workloads. |
| B11 | [22 tool cases](workflow-bench.md#tool-timings), E003 repair, spelling collision and CLI/editor mismatch | Measure stateful sessions, changed files, diagnostic recovery and all option combinations in scope. |
| B12 | [29 package tests and local archive rehearsal](workflow-bench.md#package-resolution). Root lock and version overwrite defects. | Repair workspace discovery and test the signed index, upgrades and rollback. |
| B13 | [LSP fixes and DAP stops](workflow-bench.md#debugging). Future state visible. Native faults reported line zero. | Exercise edits and breakpoints in real editors, including native stepping across files. |
| B14 | [Ten of eleven public book links worked](experience.md#learning-path). Measured [45 pages](pages.csv). WASM fixtures missing. | Restore the lesson, fix the fixture count and time accessible browser journeys. |
| B15 | [5,418 loopback responses](runtime-bench.md#live-http-server) including Go. [GET skipped the peer](effects.md#the-client-and-server-differ). | Prove network effects and time real TLS client and server paths. |
| B16 | [Two SQL probes](effects.md#the-client-and-server-differ) returned unexpected fields. No live driver benchmark. | Verify durable rows, rollback and error handling before timing both databases. |
| B17 | [Linux install and cross-builds](release.md#delivery-and-debugging). [Corrupt update refused, WASM digest mismatch](workflow-bench.md#installation-and-identity). macOS build failed. OCI passed. | Reproduce and install each archive on its declared host. Test interruption and rollback. |
| B18 | ARM and RISC-V emulation and object checks | Collect physical boot, reset, checksum, memory and timing results per board. |
| B19 | Host examples and two SPIR-V headers | Verify actual device execution, readback error and transfer cost. |
| B20 | Python interop tests passed. [CSV row access](contracts.md#csv-as-a-shared-mistake) and [JSON projection](ingestion.md) failed. | Check malformed rows, schema round trips and conversion costs at scale. |
| B21 | [Tool comparisons](comparisons.md#search) and [six capped runs](containers.csv). Extra jq probes failed. | Fix silent errors and repeat matched comparisons across input distributions on this machine. |
| B22 | [50 reference answers](release.md#external-validation) ran. No study results. | Run both pinned models and all five learner sessions. |
| B23 | Workspace, hooks, lint and individual release checks. README generation differed. | Reconcile generated files and run the complete local release rehearsal on one candidate. |

## What green checks missed

1. **WASM denominator.** The [script](../../../../scripts/verify_wasm_targets.sh) skips absent inputs before counting.
   Four requested stems were absent, namely `bas_arith`, `bas_strings`, `board_cap` and `fn_closures`.
   Resolve the fixture names and fail when expected files disappear. The broader Rust tests have separate coverage.
2. **Artifact drift.** The packaged CLI passed book drift checking but failed `prpl doc --readme --check docs/readme_doc_test.prpl`.
   The debug compiler passed the README check. Regeneration in a temporary copy changed two attribution lines.
   Match the release tool and generated pages by digest. Distinguish editorial drift from an execution failure.
3. **Catalog drift.** All 24 registered module imports passed a Level 3 check with a trivial print.
   The [registry](../../../../crates/prpl-stdlib/src/effect_modules.rs) comments say 22. The guide says 23 and omits `std/log`.
   The [member lookup](../../../../crates/prpl-stdlib/src/catalog.rs#L669) has 19 named branches.
   Map, set, buf, once and pool need explicit coverage or an explanation of their alternative interfaces.
4. **Assurance.** Matching engines accepted an invalid named constraint. The browser test expects the disputed proof label.
   The alpha CLI reports a perfect mutation percentage without generating a mutant.
   Preserve independent negative cases even when all other suites pass.
5. **Evidence age.** The [release script](../../../../scripts/verify_release.sh) inspects saved benchmark reports.
   Bind each report to the candidate’s tool hashes and inputs. Rerun changed workloads before publishing comparisons.

## Limits

Local runtime sanitizer results cover the current C harness.
They leave future HTTP, database and native debugger paths unqualified.
No new full Rust or browser mutation campaign, long fuzz soak, complete coverage measurement or independent release rebuild ran.
I did not validate live package publication, cross-host recovery, every library contract or every target combination.
No physical board, GPU, Windows host, Apple Silicon host, human session or pinned model run was verified.
See the [benchmark protocol](beta-benchmark.md) for the remaining measurements.
