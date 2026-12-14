# End-to-end benchmark for a polished PRPL beta

[Measured comparisons](benchmarks.md) · [Measured programs](workloads.md) · [All 72 requirement mappings](requirements.md)

This is a proposed benchmark specification. It contains no implementation.
Use the [65-case suite](acceptance-suite.md) for fixtures, expected outcomes, recovery and release integration.
The [scenario index](scenarios.csv) and [295 catalog entries](surface.csv) define the initial inventory.
Use the [ledger](verification.md) for what actually ran.
The [matched measurements](comparisons.md), [language probes](contracts.md) and [integrity checks](ingestion.md) provide a starting baseline.

**Alpha exit.** Fix incorrect results, complete the promised targets and gather reproducible baselines.
Each supported path needs a positive case, a deliberate failure and a recovery check.
Keep missing evidence visible even when the implementation exists.

**Beta.** Repeat the same cases against the frozen alpha baseline and polished candidate.
Measure clarity, responsiveness, speed, resource cost and reliability. Publish regressions alongside improvements.
If a correctness issue appears, reopen the affected alpha finding before accepting a faster result.

## One continuous journey

Start from an empty host and a browser with no saved project.
Record whether a newcomer can finish each step without using a repository checkout.

1. Find the language, run an editable example and fix a type error using only its diagnostic.
2. Install a verified archive. Recreate the same example locally, format it and compare browser, VM and native output.
3. Turn the example into a package. Add a constrained port, a duration and an error variant.
4. Import the function from a second package. Break it on purpose and observe the actual test fail.
5. Process known input, malformed records and a missing file. Account for every accepted and rejected row.
6. Bound memory, add an ordered worker limit, then compare sequential, concurrent and distributed totals.
7. Prove a true property, refute a false one and inspect a fault in the editor and debugger.
8. Serve the result over local HTTPS. Persist it, roll back a write, restart and verify the same totals.
9. Interrupt a worker and resume. Check for omissions, duplicates and orphaned resources.
10. Package the result, resolve it from a disposable signed index and repeat offline on a fresh machine.
11. Upgrade the dependency, detect an incompatible change and return to the last good version.
12. Compare the shipped CLI, generated pages, example links and trace viewer against the same candidate.

At each handoff capture the command, elapsed time, visible result, error location and next successful action.
Include one independent reference calculation. Agreement between two PRPL backends cannot detect shared mistakes.

## Workload matrix

The identifiers below group related measurements. The [index](requirements.md) associates each requirement with its primary group.
Apply cross-cutting checks such as capability enforcement, target rejection and diagnostic parity throughout.

| ID | Coverage and workload | Observable outcome and metric |
| --- | --- | --- |
| B01 | Lexing, parsing, formatting, grammar, comments, raw text, slicing and malformed input. Scale from 100 lines to 100,000. | Round-trip syntax, idempotence, error span, bytes/s, peak memory and recovery time after one edit. |
| B02 | Types, levels, aliases, defaults, generics, overloads, records, closures, recursion, destructuring, options, enums, errors, units and shapes. | Valid boundaries accepted, invalid boundaries rejected, consistent code and source span. Record check time by input size. |
| B03 | Package imports, capabilities, taint, custom decorators, metadata and quality limits. Repeat on cold and cached builds. | Same policy across check, run, test, build and editor. Count missed and incorrect diagnostics. |
| B04 | Expansion, specialization, PIR, optimization, content cache and incremental builds. Change one function, its interface and a dependency. | Compare output, traps and layouts. Measure stage time, cache hits, invalidated units and binary size. |
| B05 | Reference VM, C11, Cranelift, LLVM, scalar and SIMD. Use integers, floats, Unicode, arrays, branch-heavy loops and real programs. | Compare exact output, status, fault position, NaNs and signed zero. Split compilation, startup and steady execution. |
| B06 | All built-ins, core methods and stdlib signatures. Test empty, singleton, large, wrong-type and unsupported-target inputs. | Coverage per signature, byte agreement, allocated bytes per item, call rate and descriptive rejection. |
| B07 | Tree, slab, auto and fixed slabs. Exercise nested limits, spill policies, rings, boards, worker pools, early exit and retained results. | Peak live bytes, RSS, spill bytes, allocation count, high-water mark, cleanup and repeated-run growth. |
| B08 | Generators, cancellation, `cap` 1/2/4/8, deferred cleanup, scheduler fairness and slow consumers. | Ordered results, actual overlap, pull count, peak queue depth, tail latency and cancellation delay. |
| B09 | Stages, transport negotiation, checkpoints and traces. Compare one process, two local workers and separate local containers. Cross-host testing is optional. | Verified transport, committed work, restart delay, lost or repeated rows, trace continuity and per-node memory. |
| B10 | Test tiers, snapshots, fuzzing, coverage, mutation, proof, translation validation and negative controls. | Trial counts, killed and surviving mutants, actual covered statements, solver time, verified counterexamples and unknowns. |
| B11 | CLI discovery, REPL state, spell, fix, profile, AST, shake, signatures and completions. Include typo and stale-file recovery. | First output, total time, no-op stability, correct patch, undo and machine-readable output. |
| B12 | Workspaces, private dependencies, registry, trust, lock, audit, versions, freeze, package licenses and local publish rehearsal. | Cold fetch, warm offline build, byte-identical locks, correct change classification, rollback and integrity rejection. |
| B13 | Editor integrations, LSP and VM/native DAP. Open one file and a large workspace. Rename, hover, step, inspect and reconnect. | Time to first diagnostic, completion and breakpoint. Count wrong locations, stale edits and leftover processes. |
| B14 | Documentation, browser VM, WASM-JIT, WASI, web worker, search, sharing, navigation and demos. Test desktop and mobile layouts. | Bytes transferred, time to usable editor, first result, every deep link, keyboard completion and preserved edits. |
| B15 | HTTP client, server and TLS. Loopback GET, POST, PUT, DELETE and custom requests with small and large bodies. | Compare status, headers and body. Time handshake, warm requests, redirect limit, timeout, failure and shutdown. |
| B16 | SQLite and live PostgreSQL. Use 1, 1,000 and 100,000 rows, prepared statements, concurrent readers and rollback. | Exact typed rows, durable restart, committed operations/s, p95 latency, leaked connections and canceled statements. |
| B17 | Desktop release matrix, reproducible builds, installation, upgrades, sandbox, OCI, provenance and optional library costs. | Independent digests, clean-host execution, install time, static size, dependency list, permissions and safe failed upgrade. |
| B18 | Seven MCU presets. Link firmware, boot a real board, process a fixed sensor sequence and repeat after reset. | UART or RTT checksum, flash bytes, stack high-water mark, cycles per sample and timing spread. |
| B19 | GPU generation and real dispatch. Test both examples at small, uneven and large sizes on each declared API. | Validate modules, record adapter and driver, separate upload, kernel and readback. Compare CPU error and total speed. |
| B20 | Python bindings, Arrow, Parquet, CSV, JSON, files and process interop. Round-trip nulls, Unicode and invalid schemas. | Row fidelity, rejected offsets, copies, conversion time, bytes/s and peak memory. |
| B21 | Search, filtering and typed aggregation. Compare grep, rg, jq and equivalent compiled and interpreted implementations. | Output digest and exit status first. Record startup, throughput, memory, binary sizes and failure behavior. |
| B22 | Five learners, pinned model studies and language adoption. Include follow-up work after the first success. | Unaided completion, time to repair, first-pass correctness, tokens, latency and repeat-use errors. |
| B23 | Contributor workflow, formatting, lint, test tiers, local hooks, release scripts and generated artifacts. | Clean failure, meaningful denominator, reproducible report, total verification time and unchanged unrelated work. |

## Coverage accounting

Freeze a manifest for the release revision. List every enabled combination and document exclusions before measuring.
Derive inventory from the owning catalogs. A case that silently disappears must fail the inventory check.

| Inventory at review | Required expansion |
| --- | --- |
| 25 workspace crates and 56 existing requirements plus 16 change requirements | Map each scenario to a named test, expected output and artifact. Track traceability separately from a pass. |
| 28 [CLI entries](../../../../crates/prpl-cli/src/cli_spec.rs) | Include flags, valid and invalid operands, file versus package mode, exit codes, stdout, stderr and JSON. |
| 47 [built-ins](../../../../crates/prpl-stdlib/src/builtins.rs) | Exercise each declared target and its unsupported counterpart. Check capability and taint behavior. |
| 24 [module paths](../../../../crates/prpl-stdlib/src/effect_modules.rs) | Expand module imports into calls, return types, error paths, effects and missing permissions. |
| 102 module member entries, 74 core member entries and 18 decorators in the [catalog](../../../../crates/prpl-stdlib/src/catalog.rs) | Count entries separately from callable functions. Include properties, types, level restrictions and invalid combinations. |
| 167 frozen cases, 24 top-level examples and 23 pattern projects | Include all package examples, IDE projects, book and README links, shell commands and generated references too. |

The module groups below make omissions easier to spot.

- Values and data cover bits, text, map, set, buf, csv, json, stats, html and regex.
- State and execution cover queue, board, once, mem, pool and gpu.
- Effects and tooling cover fs, os, http, db, meta, testing, probe and log.

## Matched comparisons

Use the same input bytes, algorithm, output contract, precision, parallelism and failure policy.
Report library choice, compiler flags and versions. Preserve normal optimized builds as a separate user-default comparison.

| Question | Peers and controls |
| --- | --- |
| How quickly can I change and rerun a tool? | PRPL VM and native, Python, Go, Rust and Zig. Separate first install, empty build cache, warm cache and one edit. |
| How expensive is validated ingestion? | Equivalent PRPL, C, Go, Rust and Python programs. Check defaults, rejected rows and field errors before timing. |
| How efficient is numerical work? | Compare equivalent scalar and vector loops against C and Rust. Use runtime inputs and consume results. |
| How useful are the shipped tools? | Compare prpl-grep with rg and GNU grep. Compare prpl-jq with jq. Keep compiled scanners separate. |
| How costly is a service? | Compare matched Go and PRPL endpoints on the same host, fixtures, database state, TLS policy and concurrency. |
| How useful is the IDE? | Time equivalent edit and recovery journeys in the browser and supported local editors. Record accessibility barriers separately. |

Grow data from 1 MiB through 32 MiB to 1 GiB. Include the pinned public corpus, a checkout and irregular records.
Sweep no matches, rare matches and dense output. Include long lines, split UTF-8 boundaries and final lines without newlines.
Test file input and stdin separately. Keep slurp, streaming, mmap and constrained memory in separate rows.

## How to measure and publish

1. Freeze commit, tool hashes, input digest, command, environment, CPU policy, memory limits, dependencies and reference result.
2. Verify output and status before timing. Keep cold, warm, repeated in-process and process-per-run samples separate.
3. For short commands, start with three warm-ups and 30 measured launches. Alternate peer order with a recorded seed.
4. For large jobs, start with ten paired runs on this machine. Keep raw samples and investigate wide variation.
5. Report median and spread. Use p95 and p99 only with enough requests. Show sample count beside every percentile.
6. Capture CPU time, elapsed time, peak RSS, private bytes, I/O and allocations where available. Mark unavailable counters explicitly.
7. Use independent input schedules for services. Report offered load, successful throughput, timeouts and error rate together.
8. Preserve failures, timeouts and unsupported cases. Never rank results with different answers or incomplete work.

Proposed reporting fields follow. They define a future artifact format.

```text
case_id, requirement, revision, tool_sha256, host, target, backend, flags
input_sha256, expected_digest, output_digest, expected_exit, actual_exit
cache_state, seed, repetition, elapsed_ns, cpu_ns, peak_rss_bytes, bytes_read
status, failure_reason, evidence_path, baseline_revision, reviewer
```

Use separate states for passed, failed, blocked, unmeasured and intentionally unsupported.
Publish a row per platform and backend. Link every summary to raw samples and the comparison command.
A slower correct answer belongs in the chart. A wrong answer belongs in the findings.

Keep the existing thresholds, including the 14 MiB benchmark cap, GPU tolerance, study targets and mutation gates.
Set further regression budgets only after measuring repeatability on this machine under stable conditions.
Report candidate changes against the matching baseline. Avoid a combined score that hides a failed subsystem.
