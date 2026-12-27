# Alpha.8.6 local release audit, 27 December 2026

**Release blocked.** The 04:33:15 EET public deadline passed. The agent stopped the rehearsal at 04:51:28 after 45m01. Exit 143, no cleanup errors. Only two distribution stages finished. No tag or site deployment followed. Keep the 20-minute mutation limit, one-hour rehearsal and 120 seconds through public verification. Keep Actions disabled. No more speculative rehearsals.

## Current state in plain English

| Question | Answer |
| --- | --- |
| What can I download? | [GitHub](https://github.com/thecharge/prpl-lang/releases) and [the site](https://prpl.sndv.xyz/) still showed alpha.8.5 at 05:34 EET. No alpha.8.6 tag. |
| Is the last result usable? | No. It stopped in distribution step 3 of 11 at c8d9b425. The code has changed since. |
| Where can I see it? | Run `target/bin/prpl-task release-status` from the checkout. It reads local evidence and cannot publish or grant approval. |
| What runs in PRPL now? | Task scheduling, dependency and command traces, the local report, stage 5 benchmark checks and stage 11 check order, timings and exit counts. |
| What still takes time? | Building and testing injected changes, native suites, coverage and network sampling. Package compilation alone cannot explain the delay. |
| When can we try again? | After the missed changes have evidence and the full qualification fits its budget. There is no passing candidate or credible public time yet. |

### Steps to reach the next attempt

1. Reproduce the uncovered cases using the named tests below. Check any apparently identical behavior against the contract. Keep unresolved cases visible.
2. Run the entire changed-line inventory and the additional bundled checks for the same clean revision. Verify the signed package reports. The current implementation runs the two methods in sequence. It has **no demonstrated time saving** across both. The earlier 951-second conventional result would leave about 249 seconds out of 1,200. Collect timings per package, reuse only matching receipts and prove the critical path before starting a full rehearsal.
3. Rehearse all 11 distribution steps within 3,600 seconds. Compare both independent archives and run subsequent checks against the extracted compiler. Check that the duplicate fuzz and WebAssembly invocations reuse only matching evidence. Record totals for work executed and reused. Check cleanup and evidence before sealing.
4. Promote the exact verified distribution through the release Taskfile within 120 seconds. Check remote policy first. Verify the public tag, downloads, release and site over HTTPS. Record the end-to-end time as well. A local success cannot establish public availability.

### Where PRPL takes over

- [release_status.prpl](../../../scripts/release_status.prpl) distinguishes the current and previous revisions, open or failed steps, elapsed time and cache hits. With no per-check records on the stopped run, it says so. Set `PRPL_RELEASE_EVIDENCE` to inspect another folder.
- [verify_release_benchmarks.prpl](../../../scripts/verify_release_benchmarks.prpl) replaces the inline Python in stage 5. The packaged task runner and compiler verified two **saved** benchmark reports in 14 ms locally. This does not remeasure a GiB of data.
- [verify_release_checks.prpl](../../../scripts/verify_release_checks.prpl) checks [the ordered list](../../../scripts/release_checks.txt) and each result. The packaged jq and grep tools independently extract and count exit codes. The [five local integration tests](../../../tests/hooks/test_packaged_report.py) covered failed and malformed records, order, reuse, interruption and recovery. They rejected 13 altered benchmark reports.
- Python still supervises processes, selects Rust tests, verifies receipts and checks asset integrity. Shell invokes system tools, packages binaries and coordinates publication. Porting the two checks does not change the cost of the compilers or the slow tests.

### Mutation findings

The earlier conventional campaign classified 1,038 changes, including 115 compiler rejections. The additional bundled run listed 798 killed, 121 surviving, 11 uncovered, four timed out and four ignored. Four kills lacked a named test. These are different inventories. Neither campaign qualifies a later revision.

The following targeted replays use older reports as the source of IDs. A caught change needs a named failing test. An unresolved ID still needs review. Replaying a subset cannot issue a release receipt.

| Package | Caught | Still missed |
| --- | ---: | ---: |
| Macro expansion | 8 | 0 |
| Package manager | 9 | 0 |
| Optimizer | 13 | 0 |
| SMT | 4 | 0 |
| Standard library | 1 | 11 |
| VM | 3 | 1 |
| LLVM | 18 | 4 |
| Total at 24514981 | 56 | 16 |

In the isolated C11 replay I omitted a sanitizer script, book files and then the books' CSV input. Those baseline failures gave no mutation credit. I restored the inputs and verified 25 book and two README cases in both memory backends. New regression tests cover source digests, lock errors, symbolic loop bounds, LLVM signatures and invalid right operands. Their normal test runs passed. Record mutation outcomes separately.

The type checker's default operator set produced **zero** changes. The additional operators identify 11 changes on the new sort and search lines, including removal of match arms. The two new tests caught all 11 by name in a targeted replay and the full package run. The driver now requests that wider set on this package and still rejects empty reports. The earlier note about unrelated constant functions did not explain this gap.

### Follow-up measurements and fixes

| What ran | Outcome | Scope |
| --- | --- | --- |
| Real package collection at 495dded0 | 55.062 s to build and test, 0.006 s to verify the two cached reports | All 11 type-checker mutations and one diagnostics mutation caught by named tests. The full conventional inventory was 1,038 across 13 packages. |
| C11 replay on a separate source copy | 193 baseline tests and the order check took 8m38s. The last progress line showed 37 caught, 16 missed, two uncovered and seven pending out of 62. | Four conformance suites each had access to all 16 CPUs. I stopped this overloaded run after about 12 minutes. It produced no complete per-ID report. No credit toward release. |
| B-tree regression | Before the fix the VM returned 9 for a key in an incomplete node. C11 returned -1. Afterward both printed -1, 1, 9 for the original three calls. | The VM now excludes the count and maximum from the node count. The regression checks incomplete data, a valid key, the trailer and recovery on complete data. |
| Status report | Five integration tests passed with the packaged tools. A damaged trace failed and a restored trace worked. | `PRPL_TASK_REPORT` selects a separate span file. The report shows its path and labels it as timing evidence only. |

Use the [shared worker helper](../../../crates/prpl-backend-c11/tests/common/parallel.rs) for the 21 synchronous cases and eight cases with two sanitizer builds each. Each case keeps its own executable, assertions and VM comparison. The bundle runner divides available CPUs among its workers. It keeps scratch, Cargo products, PRPL, XDG and Zig caches in its private directory. Neither native cache reads nor writes are enabled for these measurements.

In one back-to-back comparison the packaged PRPL runner measured **88.828 s serial and 23.430 s parallel**. That is 3.79 times faster for this pair of tests. Both passed. The earlier overlapping comparison took 159.58 s and 69.54 s. Keep it separate because host load changed. Both binaries ran with `PRPL_NO_CACHE=1 NEXTEST_TEST_THREADS=6` and the same two filters. Rebuild the test binary before and after the loop scheduling change and compare using:

```bash
PRPL_NO_CACHE=1 NEXTEST_TEST_THREADS=6 cargo test --locked --test c11_p2_e2e -- \
    --test-threads=1 task_6_6_sync_conformance task_6_7_may_wait
```

Time only test execution for comparison with the saved pair. The first pair used a competing mutation replay. The second started when those builds were stopped. These timings do not predict the entire test campaign.

The bundled tool runs coverage and then checks order dependencies. See [Mutastic 1.5.4 order checking](https://docs.rs/crate/mutastic-core/1.5.4/source/src/order.rs). This is why the test count can reach its target before the tool finishes. The earlier bundled C11 run took 25m15s, including 13m04s for coverage. That one package alone exceeded the entire 20-minute limit. Changing how those independent builds are scheduled is a local improvement. The complete pipeline still needs a measured plan that fits both kinds of mutation testing.

The local audit folder contains `bundle12.log`, `replay9-*.log`, `replay11-*.log` and `sanitizer-pair.jsonl`. Reports from earlier commits and the private copy cannot approve a new release. Verification is still outstanding for the remaining misses, the full updated inventory, end-to-end testing, publication and live installation.

### W1 memory check

The 605 MiB label is the NDJSON input size. The two numbers in the speed table are 4,882.801 ms baseline and 71.164 ms optimized. PRPL ranks first only on optimized time. The separate table reports process peak RSS. The original measurements and [comparison sources](https://github.com/thecharge/prpl-lang/tree/main/lang-bench-360) remain separate from this follow-up.

An earlier paired host check processed 4.2 million rows with identical results in 48 invocations including warmups. The ten measured pairs per build gave these medians.

| Host version | Baseline ms | Optimized ms | Baseline peak KiB | Optimized peak KiB |
| --- | ---: | ---: | ---: | ---: |
| alpha.8.5 | 4337.82 | 91.28 | 264 | 2192 |
| alpha.8.6 candidate | 4269.73 | 57.38 | 264 | 1172 |

Optimized RSS fell in all ten pairs. The baseline RSS median stayed equal. Seven paired baseline times were slower, with a median paired ratio of 1.009. Small changes remain uncertain under load. This check measured process memory on the host. It cannot verify total machine memory, replace the Docker data or qualify later code. The local raw file is `w1-paired.jsonl`.

## Where the time went

Read `target/delivery/release-evidence.xp1zslde/{distribution,stages,cleanup}.json` on this host. The old order was deep checks (1,121.692 s), documentation and package preparation (299.862 s), then delivery (interrupted after roughly 1,228 s). It had already run 129 suites with 1,061 trials on each interpreter and C11. The second step was about 11% of the 45 minutes. A previous coverage run took about 911 s. HTTP needs at least 382 s alone. Adding those two later costs to the stopped run gives about 3,994 s, already over an hour. This is a risk estimate from different runs. There is no complete baseline for this candidate.

The release worker explicitly disabled the stage cache. Earlier checks also defaulted to a debug compiler. Later checks used the extracted release compiler. Even with caching on, the commands, environment and compiler bytes could differ. This is enough to explain wasted work. It does not show intent. See the [language audit](alpha86-audit.md), [delivery study](alpha86-delivery.md) and [recovery evidence](alpha86-recovery.md).

## Decisions by layer

- Schedule one graph from [PRPL's Taskfile](../../../Taskfile.yml). [Bazel's action cache](https://bazel.build/remote/caching) separates the identity of work from its outputs. [Reverse dependencies](https://bazel.build/query/language) and [test isolation](https://bazel.build/reference/test-encyclopedia) matter when selecting tests. Use conservative groups today. Compiler, runtime, shared tests, Taskfile and script changes invalidate all listed groups. A site-only change preserves formal results. Nextest and coverage bind the full tracked tree. Every unknown release group executes. No claim of per-test dependency tracking.
- [Cargo timings](https://doc.rust-lang.org/cargo/reference/timings.html) identify blocking builds. Keep [profile](https://doc.rust-lang.org/cargo/reference/profiles.html) and [artifact cache](https://doc.rust-lang.org/cargo/reference/build-cache.html) boundaries. Preserve both independent clean compiler and archive builds. Extract the compared bytes once **before** running deep checks. Use that compiler for fuzz, WebAssembly and delivery. Keep archive timestamps, ownership and order deterministic per [Reproducible Builds](https://reproducible-builds.org/docs/archives/). Bind evidence to the output inventory and compiler per [SLSA provenance](https://slsa.dev/spec/v1.2/build-provenance). The local MAC is no external attestation.
- Use the verified native archive and a content-tagged [Docker build cache](https://docs.docker.com/build/cache/optimize/). Keep private scratch bounded. [tmpfs can swap](https://docs.kernel.org/filesystems/tmpfs.html). Space reclaimed and bytes written to a drive measure different things. Retain one current coverage summary after success and separate failure evidence. Check its digest before reuse. Never reuse instrumented objects as release binaries.
- [nextest groups](https://nexte.st/docs/configuration/test-groups/) bound competing jobs. [Test archives](https://nexte.st/docs/ci-features/archiving/) can separate build and run only for identical features and paths. Keep one independent process per test. Keep [LLVM profiles](https://clang.llvm.org/docs/SourceBasedCodeCoverage.html) separate. Never run [browser shards](https://playwright.dev/docs/test-sharding) or coverage next to a measured performance run. Browser journeys and network measurements remain fresh.
- [cargo-mutants](https://mutants.rs/in-diff.html) selects changed lines. A change to tests alone can change their effectiveness. [Stryker incremental testing](https://stryker-mutator.io/docs/stryker-js/incremental/) also tracks tests. [Mutastic](https://github.com/mutastic/mutastic-rs) can build many switchable changes together and select tests by coverage. Verify the source, each status and named catching test. Never substitute the score for the full selected conventional inventory. A result without a scored change cannot demonstrate coverage.
- [Trace context](https://www.w3.org/TR/trace-context/) links tasks, parallel children and commands by IDs. Record durations using a monotonic clock. The [runner guide](../../../docs/guides/taskfile-runner.md) shows export through PRPL to a local [OTLP](https://opentelemetry.io/docs/specs/otlp/) collector. The runner records steps it manages, release stages and wrapped checks. A shell script can still contain uninstrumented commands. Forced termination can interrupt report assembly.
- [Release engineering](https://sre.google/sre-book/release-engineering/) separates building from promotion. Recheck the sealed rehearsal, all 25 check outcomes, tested assets and Pages tree before reusing them. Keep the push hooks and [asset digest checks](https://docs.github.com/en/rest/releases/assets). [GitHub Pages](https://docs.github.com/en/pages/getting-started-with-github-pages/creating-a-github-pages-site) can take up to 10 minutes to update. A branch push cannot certify public delivery. Check the home page, docs, comparison, IDE, WASM, results and report bytes over HTTPS. Stop on stale content. Keep promotion inside the agreed limit.

## Local measurements

At b6072f3e, with the candidate CLI pinned to SHA-256 `4b4e02160ef51daf57483a6395684e47ab8f02c500157a61d5824dacd86887e3`, runner `6aa4075718c7f16746b55e8108853c1f5f7ac069e6eeb5ecb01e058b4f40cb1d`.

| PRPL operation | Executed | Reused | Evidence |
| --- | ---: | ---: | --- |
| Root gate-formal | 31.146 s | 0.537 and 0.533 s | Solver adapters, certificates, IR and Quint. Stage receipt 8ac9f1599454. |
| WebAssembly command in deep and distribution scripts | 36.114 s | 0.601 s | 14/14 Wasmtime and 14/14 Chromium against VM. Receipt 9a693903f9d4. |

These are task or command spans on a host with populated compiler caches. The WebAssembly pair used the two exact commands in a temporary Taskfile. Full rehearsal speed is unknown. The duplicate fuzz commands now match, but the prior 380 s is no measured saving. Compare independent complete runs with [compare_release_stages.py](../../../scripts/compare_release_stages.py) after closing the blockers. Reproduce the formal pair with a clean checkout and prepared tools. Use the same environment for both commands.

```bash
PRPL_STAGE_CACHE=0 target/bin/prpl-task --report target/delivery/formal-run.jsonl gate-formal
target/bin/prpl-task --report target/delivery/formal-reuse.jsonl gate-formal
```

Local raw traces are in the sibling audit directory `prpl-alpha-8-6-audit-5d5bfd99/recovery` as `formal-{cold,warm,repeat}.jsonl` and `wasm-pair.jsonl`. These measure the pipeline change before the later regression tests. No release credit transfers from that revision.
