# Alpha.8.6 local release audit, 27 December 2026

**Release blocked.** The 04:33:15 EET public deadline passed. The agent stopped the rehearsal at 04:51:28 after 45m01. Exit 143, no cleanup errors. Only two distribution stages finished. No tag or site deployment followed. Keep the 20-minute mutation limit, one-hour rehearsal and 120 seconds through public verification. Keep Actions disabled. No more speculative rehearsals.

## Release check at 08:26 EET

The 08:22 attempt stopped at the clean checkout check. All 11 distribution stages remain unqualified.
Prerequisites ran in 4.215 seconds for 27 checks. The release task failed in 4.453 seconds.
Automatic approval rejected a broad local main commit before mutation testing. No tag or site update followed.
The approved procedure still needs a clean commit, complete mutation evidence and a passing rehearsal.

### Security and runtime checks

Run `PRPL_BIN="$PWD/target/bin/prpl" target/bin/prpl-task gate-security` on the local candidate.
The two security tasks run once each during delivery and publication checks.
The [routing test](../../../tests/hooks/test_task_delivery.py) injects each failure, checks immediate stop and verifies recovery.
It exercises 50 calls in 12 runs. Each component uses the selected compiler.
The real compiler `b191d83e87ab4a43630f73fe0ce6fa787597e48216d685a767db03c409080473` passed the task in 3.816 seconds.
The suite passed 21 STRIDE tests, two control tests, four IDE tests, local package publication and site inputs.
The [AppSec specification](../../specs/verification-testing-and-appsec-pipeline/spec.md) lists more requirements.
The package script emits unsigned SLSA provenance. The local package fixture's temporary signature cannot cover release artifacts.
The host lacked Cosign, CodeQL, Semgrep, TruffleHog and cargo-audit on its path.
The verified results do not cover those requirements.

Mull 0.35.0 reported 81 percent but returned failure when no threshold was set.
The previous shell command ignored the exit status. The new [Mull gate](../../../scripts/verify_runtime_mutations.sh) explicitly requests the existing 80 percent threshold.
See [Mull threshold support](https://github.com/mull-project/mull/pull/1045).
It requires a successful exit and one valid score. The real host run passed at 81 percent.
All three embedded components passed at 100 percent each.
The [failure controls](../../../tests/hooks/test_proof_results.py) reject a failing command even with a perfect score.
The [PRPL controller](../../../scripts/runtime_mutations.prpl) verified 29 selected sites in one hosted C build.
All 17 controls passed before and after the mutations.
The [LLVM IR test](../../../crates/prpl-backend-llvm/tests/ir_mutation_bundle.rs) covered 27 selections with a shared executable.
The distribution keeps the hosted report with its compiler identity and output hash.

### Rust bundle evidence

Local Mutastic checks confirmed 241 LSP cases, 22 WASM cases and 208 standard library cases.
The first standard library run claimed success even though one case ended in a stack abort.
The receipt validator rejected the unnamed detection. The B-tree descent invariant now catches the same mutation by name.
The original campaign timed out after 1,200 seconds with 1,602 of 1,738 cases untested.
Those numbers describe the earlier source only.
The diagnostic Cargo bundle reads the exact diff, including new files. It selected 1,286 cases in 17 crates.
The baseline build took 338.3 seconds for 152 test executables with 1,219 named tests.
These are compilation and inventory measurements. Full replay and qualification remain open.

### Matched performance checks

Twenty alternating rounds compared identical inputs on CPUs 0 through 7 with four warmups and checked outputs.
For W4 the broken candidate ran a sampled workload serially. The corrected generated C started eight workers.
Median optimized time fell from 18.352 to 5.260 ms. All twenty paired comparisons favored the fix.
On the original unsampled task, alpha.8.5 measured 2.550 ms against 2.595 ms for the corrected build.
The two workloads use different measurements. Keep W4 unranked.
The same W2 input took 19.435 ms on alpha.8.5 and 17.964 ms on the corrected build.
These controls used the earlier `3cc39cb2` compiler. The final candidate needs its own complete matrix.

### Streaming report reader

The old packaged tool emitted two null values for one formatted report.
The [packaged tests](../../../tests/hooks/test_packaged_report.py) cover nested records, escaped quotes, malformed frames, multiple chunks, pipes and bindings.
Thirteen tests passed against the rebuilt tools. The formatted report now returns a single build count of one.
The independent pressure test used 65,536 input rows and returned 32,768 matches with either binding mode.

## Earlier status and investigation

| Question | Answer |
| --- | --- |
| What can I download? | [GitHub](https://github.com/thecharge/prpl-lang/releases) and [the site](https://prpl.sndv.xyz/) still showed alpha.8.5 at 05:34 EET. No alpha.8.6 tag. |
| Is the last result usable? | No. It stopped in distribution step 3 of 11 at c8d9b425. The code has changed since. |
| Where can I see it? | Run `target/bin/prpl-task release-status` from the checkout. It reads local evidence and cannot publish or grant approval. |
| What runs in PRPL now? | Task execution, job scheduling, command traces, the local report, the packaging budget, benchmark validation and final check counts. |
| What still takes time? | Building and testing injected changes, native suites, coverage and network sampling. Package compilation alone cannot explain the delay. |
| When can we try again? | After the missed changes have evidence and the full qualification fits its budget. There is no passing candidate or credible public time yet. |

### Steps to reach the next attempt

1. Reproduce the uncovered cases using the named tests below. Check any apparently identical behavior against the contract. Keep unresolved cases visible.
2. Run the entire changed-line inventory and the additional bundled checks for the same clean revision. Verify the signed package reports. The current implementation runs the two methods in sequence. It has **no demonstrated time saving** across both. The earlier 951-second conventional result would leave about 249 seconds out of 1,200. Collect timings per package, reuse only matching receipts and prove the critical path before starting a full rehearsal.
3. Rehearse all 11 distribution steps within 3,600 seconds. Compare both independent archives and run subsequent checks against the extracted compiler. Check that the duplicate fuzz and WebAssembly invocations reuse only matching evidence. Record totals for work executed and reused. Check cleanup and evidence before sealing.
4. Promote the exact verified distribution through the release Taskfile within 120 seconds. Check remote policy first. Verify the public tag, downloads, release and site over HTTPS. Record the end-to-end time as well. A local success cannot establish public availability.

### Where PRPL takes over

- [release_plan.prpl](../../../scripts/release_plan.prpl) schedules rehearsal and publication steps and the distribution jobs. Preview the actual order with `target/bin/prpl-task release-plan`.
- [packaging_time.prpl](../../../scripts/packaging_time.prpl) decides whether packaging meets the required improvement. The packaged runner calls it during the build.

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

## Comparison evidence

The read-only review of e8763bfa matched 100 source hashes and 588 statistics for 1,120 timings across 84 variants. The canonical and portal results matched byte for byte. The saved compiler digest starts with 4b4e0216. The VM library changed afterward. A new compiler must match that digest or run the comparison again. A ranking or hardware measurement is never a required constant.

The previous [table test](../../../tests/hooks/test_language_comparison.py) required PRPL to win W1 with two specific times. Check every displayed rank, both measurements, ties and the unranked W4 against independent inputs. Use a changed winner as a negative control for a frozen label. One RSS sample per row cannot prove a regression. Preserve the HTTP, memory and timing comparisons in the workflow.

The copied [methodology](../../../lang-bench-360/METHODOLOGY.md) referenced four source paths absent from the Pages tree. Resolve each against the release source, check its tracked file before shipping and fetch the corresponding public path after tag publication. Check the [roster](../../../.agents/skills/lang-bench-360/languages.toml) against the full build and measurement inventory, including baseline and repeat builds. Bind compiler and harness digests to the results. Record the archive checksums, empty-prefix installation and all four tool outputs with the [public verification](release-graph.md#public).

The audit findings and required proofs are grouped by [release graph](release-graph.md), [language and editors](language-assurance.md) and [runtime targets](target-assurance.md). They remain open until the matching candidate passes.

## Candidate audit on 27 December

The two independent Linux compiler builds in `pair11.log` finished together in 233.589 seconds using the verified Z3 dependency. Both produced SHA-256 `385110bbf039fb63d87e11a207cf464aa81d58eb0c753e135579c25f5eeff2ee`. The following are local checks before sealing. They cannot authorize a tag or a deployment.

| Check | Observation | Reproduce |
| --- | --- | --- |
| Release graph | Nine tests passed. A changed graph adds five jobs and retires one. The tests reject missing handlers, broken order, a cycle, missing or extra results and unsafe overlap. Three stage tests also passed, including actual interruption. | `python3 -B tests/hooks/test_release_graph.py` and `python3 -B tests/hooks/test_release_stages.py` |
| Prerequisites | Seven tests passed. Missing mutation tools prevented compiler startup. Restoring the host tools allowed the check. Network downloads remain separate. | `python3 -B tests/hooks/test_release_prerequisites.py target/bin/prpl-task` |
| Mutation selection | A temporary four-package workspace gave sites unique to each tool, a shared package and a package with no sites. A signed report missing a package failed. Both inventories must agree with their respective results. | `python3 -B tests/hooks/test_mutation_bundles.py` and `python3 -B tests/hooks/test_qualification.py` |
| Native tests | Three focused tests passed on the rebuilt debug compiler. Cases cover a symbol collision, one failed link, isolated runtime failure and filtering. The runner must fall back to individual builds if a group fails. | `PRPL_NO_CACHE=1 PRPL_BIN=target/debug/prpl python3 -B tests/hooks/test_runner_trust.py` |
| Reference programs | All 50 passed. A missing ID and a failed reference both stopped verification. No model was evaluated. | `python3 -B tests/hooks/test_release_oracle.py` and `python3 -B benchmarks/constrained_decoding/run_benchmark.py --mode oracle` with the candidate in `PRPL_BIN` |
| Runtime | The same compiler passed embedded QEMU, 14 programs on each of WASI Preview 1, Preview 2 and Chromium, and eight rootless OCI cases plus a denied write. | `embedded11.log`, `wasm11.log` and `oci11.log` |
| Math | 816 reference vectors passed separately on VM, C11, optimized C11, LLVM and Chromium WASM. WebGPU used SwiftShader. This does not establish physical GPU performance. | `math11.json` and `benchmarks/scalar_math/qualified.json` |
| Scan and search | The local 1 GiB test reported 2.13 MB local and 1.36 MB distributed peak RSS. The comparison recorded the cgroup OOM signal. Search matched 16,584 literal hits and 40 files. Search recorded 83 distributed spans. | `scan11.jEmdl0Kq/test.log` and the adjacent raw reports. These measurements are separate from W1. |

### Timing boundaries

The following paired test measurements use the same test inventory per row. They do not measure total delivery time. Concurrency applies only where tests have isolated outputs.

| Test scope | Serial | Parallel |
| --- | ---: | ---: |
| Generated parity, 112 programs | 116.83 s | 43.78 s |
| WASI and browser test cases | 103.82 s | 42.66 s |
| 37 C11 tests | 88.83 s | 23.43 s |

The PRPL planner selects jobs and groups independent handlers. The host validates coverage and prerequisites independently before running that schedule. The packaged compiler evaluates the 40 percent packaging threshold with integer nanoseconds. A duration one nanosecond over budget fails. Python samples the host monotonic clock because PRPL's current VM clock has a separate origin per process. The full delivery checks still include native tools, Cargo, external mutation engines, containers, browsers and network services.

### Local comparison and task trace

The fresh seven-language run on this compiler took 10 minutes and 27 seconds. All 84 variants passed 252 correctness checks. The auditor recomputed statistics from 1,120 timed samples and checked the tool, input and report identities. PRPL W1 measured 3,434.808 ms baseline and 32.426 ms optimized. Its single peak samples were 312 KiB and 1,152 KiB. These observations cannot establish a memory trend. The full report keeps W4 unranked.

Both builds produced the same updated runner, SHA-256 `e71acfca550cba79399fd34eb3d245798e3664033ed1d8ed5a44e380bb12ab05`. The two concurrent benchmark fixtures group output to prevent interleaved writes. Both still check exact worker outputs. See [Go Task output modes](https://taskfile.dev/docs/guide/output) and [the measured data](../../../benchmarks/prpl_task/taskfile_bench.json).

Four native report tests included forced interruption, recovery under a new trace ID, real OTLP delivery and cache invalidation. The preview emitted eight spans in `plan12.jsonl`. All 24 candidate runner tests passed in 113.365 seconds. The comparison passed six tests and a keyboard and layout check at five widths. The browser suite passed 22 tests. The local site matched a fresh build with 747 files and zero broken links. Verification included 36 IDE projects and 78 documentation files. Public verification remains separate.

### Final local guard checks

- The isolated editor campaign in `tests/hooks/test_editor_mutations.py` took 85.921 seconds. Each of four changes failed its designated regression. The restored type checker, CSV completion and spelling tests passed. See `editor-mutations13.log`. The library index test includes both built-in functions and module headings and checks for duplicate links.
- `tests/hooks/test_alpha8_scope.py` checks the existing 153 mapped findings and the presence of all 1,668 reviewed task IDs in 50 sections. The inventory includes open work. It does not certify resolution.
- The hook suite rejected a misplaced key before PRPL planning. Its recovery passed. The final prerequisite, qualification and graph suites passed 7, 14 and 9 tests respectively. The site, IDE and docs checks passed again. The environment and configuration review covered 436 entries.
- Whole-release mutation evidence is missing. The clean candidate requirement rejected verification of the edited checkout. No release rehearsal or promotion result is claimed here.
