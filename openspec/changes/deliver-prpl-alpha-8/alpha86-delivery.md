# Shipping PRPL 1.0.0-alpha.8.6

Decision on 26 December 2026 for local main `5d5bfd99` and public `a14217e3` (alpha.8.5).

**Hold publication.** The [compiler and test audit](alpha86-audit.md) includes wrong results, an undetected mutation and failed review.
The root Taskfile currently permits incomplete evidence. No package at the release path qualifies this revision.
Keep the [existing scope](qualification.md), nine-stage review order, [39.1–31](tasks.md#39-local-qualification)
and all [recovery tests](tasks.md#alpha86-recovery-and-delivery). The owner subsequently authorized publication after all checks pass. See [recovery](alpha86-recovery.md).

## The timing decision

An eight-core Ryzen 7 PRO 8840HS with 16 logical CPUs and 58 GiB RAM built the debug CLI in 20.296 s.
An unchanged repeat took 0.092 s. Those numbers use the existing Cargo target and dependencies.
Two **independent release builds** used empty target directories and a verified prebuilt Z3.
They took 117.604 and 164.756 s sequentially under competing test load. Their bytes matched.
This proves repeatability for that pair. The sum is not a prediction of concurrent wall time.
Measure idle and concurrent pairs before attributing the difference to the compiler or scheduler.

There is a stronger constraint than these observations. On a fresh full run,
[`verify_delivery.sh`](../../../scripts/verify_delivery.sh#L262) calls the HTTP driver twice in sequence.
[The driver](../../../benchmarks/http_ping/run.py#L363) serializes two depths, ten pairs per depth,
two servers per pair and three measured seconds per server. Each report adds a 30-second soak.
There are **2 × (2 × 10 × 2 × 3 + 30) = 300 measured seconds**.
The [load generator](../../../benchmarks/http_ping/load.go#L62) warms clients concurrently for a second
before the timed part of every trial, including the soak. Across 82 sequential invocations this gives
**at least 382 seconds** before container overhead, compilation, comparison or upload.
The default benchmark mode is all. A cache hit or an omitted stage changes what was measured.
Overlapping competing performance trials would change their conditions.

The owner approved timing full testing separately on 26 December. The original workflow and code specified conflicting limits.
The current [workflow](../../../docs/dev/WORKFLOW.md) describes the separate clocks. A process timeout cannot certify a release SLA.

Measure three clocks and enforce a 120 s limit for
**promotion of a fully qualified, immutable candidate**. Preserve complete fresh qualification and report its elapsed
time and total start-to-live time separately. Time the promotion from request through remote and live acceptance,
including network waits. Establish its feasibility through rehearsals and actual delivery records.
No shorter samples, selective filters, clock resets or silent credit for old results.

## What other projects do and what applies here

| Primary evidence | PRPL experiment and decision rule |
|---|---|
| [Rust compiler quickstart](https://rustc-dev-guide.rust-lang.org/building/quickstart.html) distinguishes routine compiler tests and the costs of rebuilding its standard library. [Rust bootstrap](https://rustc-dev-guide.rust-lang.org/building/bootstrapping/what-bootstrapping-does.html) explains when stages differ. | Use the debug compiler for quick diagnostics. Carry the independent release digest into every qualifying test. Reuse prepared dependencies only when identity is verified. |
| [Cargo timings](https://doc.rust-lang.org/cargo/reference/timings.html) shows dependent units and waiting. [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html#codegen-units) explains the throughput versus generated-code tradeoff. | Compare the current one-unit build with 4 and 16 in isolated trials, keeping all other flags fixed. Check runtime, size, deterministic pairs and CPU compatibility before adopting a profile. Both Cargo.toml and scripts/build_release_cli.sh currently select one. The script replaces normal development flags and disables wrappers. |
| [Chromium test API](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/docs/testing/test_executable_api.md) discusses time-balanced shards for performance tests. [Nextest heavy tests](https://nexte.st/docs/configuration/threads-required/) gives costly tests a larger share of a fixed budget. | Partition long catalog, generated parity and book cases by historical duration. Compare sorted case, trial and target identities before and after. Count nested C compilers, test threads and mutation workers against the same budget. |
| [LLVM testing guide](https://www.llvm.org/docs/TestingGuide.html) uses small regression cases alongside whole programs. | Keep code-shape assertions. Also execute the generated object against independent answers. A small input that produces wrong output blocks every larger campaign. |
| [Google's mutation study](https://research.google/pubs/practical-mutation-testing-at-scale-a-view-from-google/) uses changed code, history and filtering to manage scale. | Derive the complete required diff from the correct public predecessor. Use history for ordering only. Retain the full baseline, denominator, fallback, exact failure and recovery. Do not copy the paper's sampling policy. |
| [Bazel action caching](https://bazel.build/versions/9.4.0/remote/caching) models inputs, outputs, environment and command. [Google release engineering](https://sre.google/sre-book/release-engineering/) describes repeatable builds and automated release steps. | Keep the local PRPL runner. Key each reusable computation by everything it reads, validate outputs and promote the exact tested bytes. Never award a fresh build result for two copies of one executable. |

These sources inform experiments. They do not establish another product's time on this host.

## Why this release took so many attempts

The 34 local commits changed 298 files. The first and last commit times span about 16 h 34 min.
Twenty retained mutation directories contain 80 worker slots, 45 unique reports, 32 repeated reports and three missing reports.
After deduplicating by content and merging overlaps, retained worker intervals cover approximately 4 h 56 min.
Unfinished intervals use the last observed file write. This is partial wall time, not two days of continuous compilation.

* Starting at alpha.7 produced 19,982 mutations. Moving to alpha.8.5 yielded 875 on the next recorded revision. HEAD has 862. Mistaken scope cost more than a linker setting could recover.
* One CLI/checker campaign spent 237 s building and 715 s on its baseline for 14 mutants. Seven C11 rows consumed 1,644 of 1,823 aggregate test seconds in a separate sample. A passing C11 baseline elsewhere took 99 s to build and 277 s to run.
* Unchanged jobs were repeated, copied reports lack sufficient provenance, and only some faults have cheap detectors. A 5 s floor can expire while a fallback is still building. A timeout is unresolved.
* The runner, installer and site can fail independently of the compiler. Discovering any of these after mutation loses the entire feedback interval.

## Execution order and stop conditions

Use local main. Keep source edits separate from candidate output. Keep the existing review order for acceptance.
Start with independent cheap checks in each phase so the operator gets one complete failure list per pass.

1. **Trust the result first** (39.32–37, 39.48). Reproduce the actual hook using temporary refs and a failing runner. Require a nonzero result and zero publish calls. Check the proposed SHA and clean tree explicitly. Restore the passing fixture. Test conditions, parallel dependencies, captured output, cleanup and cancellation using the real root task with local substitutes for every external side effect. Compare the promised Taskfile v3 behaviors against go-task. Stop on any false success.
2. **Repair demonstrated compiler and test failures** (39.40–49). Work through the audit table. For each fix keep the reduced failing program, expected values, negative control, actual product path and passing recovery. Compare existing alpha.7 migration probes and the previous alpha.8.5 tools. Reconcile all open scope and physical evidence with the owner before claiming full acceptance. Do not infer device results from emulators.
3. **Prove the installer and user journeys early** (39.50–52). Use local fixture archives first. Fix the install list, rollback, release notes, guides and asset inventory. Check the portal, books, task IDE project, interactive comparison and all generated links. Generate docs from passing examples. Replay failures before and after each correction. Verify every benchmark output at timed sizes. Run the independent seven-language Docker comparison with the candidate before release and record genuine blockers. Refuse stale or hardcoded claims.
4. **Freeze the inputs and schedule once** (39.34–40, 39.53). Refresh dependencies via the repository workflow before the release cycle, review the lock changes and repeat verification for the final revision. Record the base, commit, tree, subinputs, tools, compiler, declared cases, environment policy, fixtures, flags and expected outputs before work starts. Use private scratch for every run. Compare two clean builds of the compiler and each tool, package the compared bytes, extract once into a private directory and check the digest before and after each consumer.
5. **Rehearse all distribution checks** (39.1–31). The Taskfile and existing scripts must share an enumerated inventory. Require exact equality with executed IDs, verified inputs and complete outputs before sealing. No result from debug probes substitutes for this. Capture wall time, CPU, peak RSS, disk, queue wait, retries and slowest dependency chain. Fail on failed, missing, filtered, stale, interrupted or duplicated results. Require successful cleanup. Rehearse a missing report, changed artifact and interrupted run, then verify recovery.
6. **Publish only after independent authorization and qualification** (39.54–55). Recheck the frozen identity and remote state. Verify push policy and establish that no push can trigger GitHub Actions. Never create a linked worktree without specific consent. Refuse conflicting refs or assets. Use the repaired root `prpl-task release-publish --sla 120` under the agreed clock. Verify remote main, immutable tag and release assets before advertising downloads. Publish the exact verified Pages tree. Fetch public bytes independently, verify checksums, install in an empty prefix, execute all four tools and replay home, docs, lessons, comparison, IDE and WASM. Record actual timestamps, URLs and hashes. Stop at partial publication on any mismatch. Resume only missing steps with matching immutable inputs. Preserve alpha.8.5 and never move a released tag.

## Required distribution inventory

The [eleven-stage verifier](../../../scripts/verify_release.sh) supplies the minimum inventory, together with every additional Taskfile check and the independent release requirements.
A stage name or successful test of a comparator cannot stand in for the underlying commands.

| Stage | Required evidence at the same candidate |
|---|---|
| 1 | Ownership, formatting, lint, source policy, dependency checks, runtime, nextest, hooks, traceability, formal suite, QEMU, OCI, Tier 2, interop, fuzzing and completed mutation receipt |
| 2 | Reproducible packages, clean-host Docker installation, lifecycle and quickstart, docs, books and links |
| 3 | Coverage, web mutation, differential cases, comparison, all examples, STRIDE, frame and NPY, HTTP pairs, IDE and browser replays |
| 4–6 | WASM and site inputs, streaming 1 GiB memory and parity results, telemetry, browser journeys and tested Pages tree |
| 7–9 | 50-task oracle, ASan and UBSan, three-node chaos and recovery |
| 10–11 | Independent digests for every archive, licenses, SBOM, provenance, source identity, cleanup and complete distribution record |

## Speed experiments and acceptance

* **First failure.** Target under 60 s warm for the blocking controls and reduced programs. The full inventory took 347.203 s and reported one failed suite. An isolated default VM test reproduced that failure in 0.016 s. Run all changed package checks first. Time detection separately from complete review. A failed control prevents expensive jobs from starting. Continue collecting independent cheap failures.
* **Build.** Measure sequential and concurrent clean pairs with fixed dependencies and no other work. Then compare a dependency-only warm build. Keep workspace outputs independent. Use Cargo timings and host process counters. Never share instrumented artifacts with release builds.
* **Native test compilation.** The [native adapter](../../../crates/prpl-cli/src/test_runner/native.rs#L20) compiles on trial zero for every case and memory policy. With 368 runnable rows the ledger implies up to 736 native builds for one inventory pass. Instrument actual compiler invocations and cumulative link time first. Prototype one dispatcher per compatible suite and policy in private scratch. At most 129 suites × 2 policies would mean 258 builds if all cases can be grouped. Separate incompatible permissions, flags, diagnostics and fixture state. Retain a fresh process, timeout, seed, coverage, snapshots and execution witness for every trial. Compare to the unmodified adapter including intentional failures before integration. Keep the unbatched path wherever behavior differs. These counts model the opportunity, not measured speedup.
* **Test.** Try 1, 2 and 4 mutation workers within one 16-logical-CPU budget. Cap nested concurrency, reserve uninterrupted benchmark time and measure memory pressure. Schedule the longest shards first. Separate compile and test limits. Allow a proven detector to run first. If inconclusive, require the full fallback. An interrupted group retains diagnostics only.
* **Reuse.** Store verified original receipts with duration, provenance, output digests and explicit reuse reason. Exercise a one-file edit, fixture edit, flag change, tool update and changed output. Reuse only where the gate permits it. Cache-off conformance, independent builds and required fresh runs stay fresh. A newly sealed report must account for every case.
* **Measure.** Compare three or more interleaved repetitions of each feasible configuration, showing all values, median and worst run. Expand sampling before claiming a percentile. Keep an improvement only with matching case sets, expected outputs, recovery controls, reproducibility, size and performance gates. Report cold qualification, warm changed-source qualification, promotion, total elapsed and failed-attempt time separately. No speedup claim until measured.
