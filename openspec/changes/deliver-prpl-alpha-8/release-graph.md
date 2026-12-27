# Release graph and acceptance evidence

This plan covers alpha.8.6 and later releases.
It records open work against [e8763bfa](https://github.com/thecharge/prpl-lang/tree/e8763bfa993d545950d6ac80de20071f7234f977).
Numbers describe the current workflow. They never define acceptance.

## What took time

The [earlier audit](alpha86-pipeline.md) has the historical commands and local evidence paths.
Read the sibling audit directory `prpl-alpha-8-6-audit-5d5bfd99/recovery` on this machine.
Keep different builds and partial campaigns separate.

| Recorded work | Observation | Boundary |
| --- | --- | --- |
| `gates8.log` and `target/delivery/release-evidence.xp1zslde` | 2,701.903 s overall and 2,681.736 s supervised | Stopped in delivery. Mutation reused earlier evidence. |
| Old stage order in `distribution.json` | Deep checks 1,121.692 s. Documentation and packaging 299.862 s. | Only these two stages completed. Their order has since changed. |
| `qual7.log` at c8d9b425 | 951.754 s for 1,038 conventional mutations | Two groups. 923 caught and 115 rejected by the compiler. |
| `bundle7-prpl-backend-c11.log` | 1,515 s including 784 s coverage, 594 s mutants and 123 s confirmation | Build took 12.2 s. The campaign failed. |
| `recover7-prpl-cli.log` | 774 s including 773 s coverage | Two mutations lacked coverage. |
| `coverage6.log` | 910.9 s including a 201 s build | Earlier instrumented run. |
| `gates8.log:2188–2192,2837–2840` | LLVM 249.678 s and generated parity 250.385 s overlapped. Parity fuzzing took 272 s. | Do not add concurrent tests. |
| `wasm-pair.jsonl` | 36.114 s execution and 0.601 s reuse | Isolated command pair. No measured fuzz reuse. |

No complete release time exists for this audited revision.
Use the [local workflow](../../../docs/dev/WORKFLOW.md) and [coding guidelines](../../../docs/guidelines/CODING_GUIDELINES.md).
The [runner guide](../../../docs/guides/taskfile-runner.md) documents the general timer's post-execution check.
Use active supervision for deadlines.

## Local implementation and remaining risks

These observations describe changes after the audited revision. They do not qualify a release.
The dispatcher reads `scripts/release_graph.txt` and verifies it against `release_policy.txt` and `release_checks.txt`.
Stage and check IDs include their scope. Comparisons join matching IDs and show additions and removals.
The seal checks the current policy, graph, invocation, revision, successful cleanup and retained outputs.
Legacy reports remain readable through the status task. They cannot authorize reuse.

| Gate | Execution and reuse boundary | Evidence still needed |
| --- | --- | --- |
| Preflight and mutations | Verify tools, checkout, tag and mutation receipt. Keep the independent campaign before rehearsal. | Run with the final commit. Include preparation and previous attempts in elapsed time. |
| Package | Keep both independent compiler builds and compare archive identities. Keep the extracted CLI for later steps. | Show both matching digests and clean host installation. |
| Deep | Content checks cover nextest, formal proofs, runtime, WASM, embedded and fuzz. Hooks, OCI, SIMD and Python remain fresh. | Verify actual successes and cache decisions. Keep external device, timing and installation checks fresh. |
| Delivery | Reuse exact inventory, generated parity, fuzz, spelling, differential and coverage receipts. Run HTTP before coverage. | Confirm full workspace cases, fresh counters, coverage floors, all live trials and browser journeys. |
| Security | Verify publishing and site input checks. Reuse WASM only when its key matches. | Check both WASM occurrences and the candidate IDE result. |
| Benchmarks | Run the scan with the extracted compiler. Time the packaged grep. Keep historical site reports separate. | Verify full dataset totals, per-node limits, OOM state, exact search output and trace links using Docker. |
| Pages | Reuse the delivery checks only when the site fingerprint matches. | Verify generated files, dry run and live pages for this candidate. |
| Reference programs | Check and run each reference in a private directory. The seal requires every ID from T01 through T50. | Confirm the fresh candidate results. This measures no model. |
| Cluster sanitizer | Compile the separate cluster fixture and check both sanitizer symbols. | Require the real execution with no sanitizer failures. |
| Cluster chaos | Keep the external exercise separate from timing windows. | The current kill follows a completed request. Recovery during an active request needs separate evidence. |
| Assets | Test substitutions on private copies. Preserve a final independent inventory before publication. | Verify archive, checksum, SBOM, provenance and compiler identity. |
| Final report | The packaged tools check the observed inventory. The supervisor seals evidence only after successful cleanup. | Verify the extracted set, environment, authenticated rehearsal, public assets and live checks. |

The reference programs, sanitizer and offline asset checks can share one bounded batch.
The policy permits this only for isolated jobs without check writers. Earlier gates remain barriers.
The dispatcher falls back to one job below eight available CPUs or one GiB of free scratch.
The shared directory size belongs to the group. Each worker records a separate exit and duration.
This measures concurrency within the group. It does not measure drive writes or prove the total deadline.
The longest stages still need full measurements before any speed claim.

Local regression commands and observations follow.

- `python3 -B tests/hooks/test_release_graph.py` exercises five added stages, one retirement and a second accidental omission.
  The isolated fixture failed with code 23. Its siblings finished and neither chaos nor sealing ran. Recovery completed.
- `python3 -B tests/hooks/test_release_stages.py` retained status 143 on interruption.
- `python3 -B tests/hooks/test_distribution_reuse.py` rejected filtered, incomplete, failed and changed evidence.
- `python3 -B tests/hooks/test_delivery.py -k coverage` exercised a tiny instrumented workspace, integration tests and Cargo documentation.
  Cargo 1.96.0 and nextest 0.9.152 produced matching harness and result inventories for the fixture.
  This does not establish full workspace equivalence or a faster run.
- `python3 -B tests/hooks/test_packaged_report.py PATH_TO_PRPL` passed with a locally assembled tool set.
  It reproduced a dropped matching NDJSON record with the former array filter. The corrected stream returned both expected values.
  Repeat against the extracted archive before release.
- Ownership and complexity checks passed locally. The configuration reader inventory needs review after all agents finish.

## Proposed scheduling and budgets

Prepare verified dependencies first. Report preparation time separately and include it in total elapsed time.
Start one monotonic clock before preparation and stop after public verification and cleanup.
Keep a second interval from clean candidate preflight for comparisons.
Do not reset the total after retries.

| Acceptance target | Seconds |
| --- | ---: |
| Preparation and preflight | 20 |
| Both mutation campaigns including shutdown | 300 |
| Distribution excluding the isolated HTTP window and final cleanup | 900 |
| Live HTTP comparisons | 430 |
| Rehearsal cleanup and sealing | 30 |
| Promotion including public checks and cleanup | 120 |
| Total | 1,800 |

These allocations are engineering targets. Existing timings exceed them.
Preserve the 1,200-second mutation limit with 15 seconds reserved for shutdown.
Preserve the one-hour rehearsal ceiling and its cleanup reserve.
Enforce the total separately. Report each missed target even if a later retry succeeds.
Both HTTP reports require at least 382 seconds before startup.
Each includes forty three-second trials and one thirty-second soak. Each trial and soak needs one warmup second.
That leaves 1,268 seconds outside HTTP, rehearsal cleanup and promotion.
Earlier conventional mutation and packaging costs alone would leave 16.384 seconds.
The current serial pipeline cannot substantiate this target.

Preserve passing mutation before rehearsal. Keep publication behind a complete authenticated rehearsal.
Run packaging first. Start independent source checks when their inputs and isolation permit.
After extraction, share the exact compiler across deep checks and delivery.
Group CPU-heavy jobs by measured cost. Keep timings exclusive and start fresh coverage after timing.
Site checks need the verified browser and generated document results.
Asset validation needs the exact final artifacts. Sealing needs all required outcomes and successful cleanup.
Move work only after proving dependencies. Keep existing execution order until then.

Record ready, admitted, start and finish times plus predecessor and resource-release events.
Compute the longest causal path across dependencies and resource waits.
Use finish minus start for observed wall time. Report overlaps, idle gaps and unexplained time separately.
On this machine, sixteen logical CPUs share eight cores. Two groups can reserve six mutation targets at four GiB each.
A roughly thirty GiB RAM filesystem cannot safely admit another large build from free-space checks alone.
[Linux tmpfs](https://docs.kernel.org/filesystems/tmpfs.html) can swap.
Use [cgroup counters](https://docs.kernel.org/admin-guide/cgroup-v2.html) and host device deltas.
Directory size changes cannot establish physical drive wear.

## Proof matrix

Each heading names an obligation in [section 47](tasks.md#47-version-independent-release-graph).
Paths are relative to the repository root.
For each task, retain the original failure, corrected result, negative control and recovery.
Record revision, compiler, toolchain, policy, selected cases, artifact hashes, timings and test outputs.
Check unit, integration and real consumer behavior. Keep immutable evidence separate from generated summaries.
Link the accepted receipt from the task before closing it. Earlier receipts never approve changed candidates.

### Policy

47.1 · `scripts/release_checks.txt`, `distribution_reuse.py:93–109`

Maintain a separately reviewed policy for required outcomes, minimum strength, freshness, target coverage and accepted evidence. Compare observed tests and artifacts with their owners' independent inventories. Reject a missing requirement even when the plan and all its generated copies agree.

### Graph

47.2 · `Taskfile.yml:237–263`, `scripts/verify_release.sh:53–131`

Resolve task dependencies, runtime inputs, outputs, exclusive resources and side effects before scheduling. Validate a unique producer for each artifact. Reject cycles, dangling edges, duplicate IDs, undeclared reads and premature descendants. Restore the edge and verify dependency order.

### Join

47.3 · `scripts/compare_release_stages.py:10–56`, `scripts/verify_release_checks.prpl:5–29`

Join by stable ID, variant and occurrence. Derive displays, totals, status and comparison from validated sets. Accept independent completion order and changed display labels. Reject reversed prerequisite order, duplicates and unmatched results. Restore a valid trace and compare again.

### Evolution

47.4 · `tests/hooks/test_release_stages.py`, `tests/hooks/test_packaged_report.py`

Add five required jobs in a fixture and migrate one retired obligation to a reviewed replacement. Verify the exact set and edge changes through every consumer. Omit one different job while preserving cardinality. Reject, restore and rerun. Keep every current release obligation.

### Versions

47.5 · `scripts/mutation_qualification.py:21–44`, `scripts/verify_compatibility.py:23–30,50–83`

Read candidate version from the workspace. Verify the previous public tag, peeled commit and archive/tool digests against reviewed pins. Run A→B and B→C including a prerelease, hotfix and changed tool inventory. Check historical exceptions only on their declared transition. Reject missing baselines and restore verified bytes.

### Migration

47.6 · `scripts/release_status.prpl:24–42`, `scripts/distribution_reuse.py:112–136`

Bind schema version, policy and graph digests to each run. Show legacy results separately. Mark incompatible rows as incomparable. Reject unknown schema, stale policy and copied owners. Repair by regenerating evidence under current rules.

### Runner

47.7 · `Taskfile.yml:16–28,193–263`, `scripts/verify_delivery.sh:13–358`

Map every command, loop expansion, failure condition and cleanup to a task and owner. Keep shell and Python adapters for system tools. Match the independent command and test inventory. Remove one nested assertion and require a failure. Recover its original behavior.

### Trace

47.8 · `scripts/release_stages.py:20–53`, `scripts/verify_otlp.sh`

Export sanitized start and end events with job IDs, dependency links, attempt, outcome, process exit and reuse reason. Collect locally and verify ancestry against actual child processes. Persist starts before launch. Interrupt a worker and require an incomplete record. Retry under a fresh attempt.

### Preflight

47.9 · `Taskfile.yml:16–28`, `scripts/release_worker.sh:169–199,374–382`

Validate clean main, hooks, tool versions, policy, images, archives, SDK, credentials when needed and free scratch before expensive builds. Preserve debug build, spelling, toolchain and native archive checks. Inject a missing image, invalid override or stale dependency. Prepare it separately and recheck all inputs.

### Mutants

47.10 · `scripts/mutation_qualification.py:47–67,133–150`, `scripts/mutation_bundles.py:37–49`

Derive affected crates from the full release increment. Reconcile both tools' selected sites, including packages unique to either tool. Never intersect inventories. Exercise changed lines, deleted files, renamed paths, no-change and zero-site cases. Require independent justification for an empty selection. Restore the missing package.

### Conventional

47.11 · `scripts/mutation_packages.py:16–63,76–101`, `scripts/mutation_workers.sh:3–25`

Schedule by measured package costs within CPU and scratch limits. Use fresh private targets and full passing baselines. Match exact selected, killed and compiler-rejected identities. Require diagnostic evidence for each rejection. Reverse group order and compare. Remove a baseline case, reject and rerun.

### Bundled

47.12 · `scripts/mutation_bundles.py:37–78,90–146`

Preserve confirmation and order checks. Test the CLI's private Git inventory. Isolate mutable source, caches and targets. Require named covering failures for every selected kill and the full score. Reject ignored, timed-out, uncovered and surviving changes. Repair tests and reconfirm.

### Campaign

47.13 · `scripts/mutation_plan.py:19–20,134–165`, `scripts/mutation_qualification.py:133–151`

Include both inventories, builds, tests, verification, report sealing and shutdown. Test slow groups under shared limits. Terminate descendants and refuse partial qualification. Recheck valid package evidence before resuming. Require a complete timed campaign before rehearsal.

### Cache

47.14 · `scripts/stage_inputs.py:14–59`, `scripts/stage_cache.py:61–154`

Cover dependency closures, generated files, build scripts, flags, tools, images, environment, compiler, host, policy, test data and command. Record outputs and original result hashes. Edit a transitive dependency, fixture, tool and unrelated document separately. Compare the invalidated set with independent expectations.

### Tamper

47.15 · `scripts/mutation_unit_cache.py:13–48,63–68`, `scripts/release_receipts.py`

The unused package helper authenticates metadata without hashing copied reports. Keep it outside qualification until fixed. Test stale signatures, changed logs, switched compilers, symlinks, missing outputs and interrupted writes. Rebuild under lock, compare inputs again and atomically seal verified outputs.

### Reuse

47.16 · `scripts/mutation_qualification.py:31–44,74–100`, `scripts/distribution_reuse.py:53–69`

Recompute both inventories at each revision. Never promote another revision's verdict. Allow cross-revision work reuse only under reviewed equivalence rules and validated dependency closure. Keep fresh campaigns, live checks and clean builds where required. Compare warm results with an independent cold run.

### Capacity

47.17 · `scripts/mutation_packages.py:76–88`, `scripts/reproducible_builds.sh:3–14`, `scripts/release_scope.py:148–158`

Grant one host budget across Cargo, nextest, native workers, containers and browsers. Reserve scratch before launch. Count physical cores and sibling threads. Queue competing jobs under pressure. Simulate low memory, occupied scratch and lost workers. Return reservations only after descendants exit.

### Writes

47.18 · `scripts/release_stages.py:34–50`, `scripts/verify_core_coverage.sh:5–25`

Record CPU seconds, peak memory, swap growth, scratch high-water, write bytes by device and free space. Compare with a reviewed budget on the same host. Reject unknown attribution or unapproved disk fallback. Release private scratch and retain compact failure evidence. Check unrelated files remain untouched.

### Stop

47.19 · `scripts/release_scope.py:48–144,161–193`, `tests/hooks/test_release_scope.py`

Inject interruption during builds, service tests, asset staging and finalization. Verify no owned child, mount, container, network, volume or temporary tree survives. Preserve unrelated resources, logs and earlier retained releases. Retry with a new owner.

### Package

47.20 · `scripts/package_stage.sh:3–19`, `scripts/package_release.sh:34–107`

Require mutation approval first. Reuse matching preflight spelling inputs. Build both compilers independently with verified read-only Z3. Compare binaries before packaging in separate empty directories. Compare archives and standalone tool bytes. Reject any substitution. Extract and pin the verified tools once.

### Install

47.21 · `scripts/package_release.sh:239–296`, `scripts/pack_cli_archive.sh:8–25`

Keep VM, native run, build, install, helper versions and quickstart checks. Native checks currently depend on finding Zig. Require an explicit result per supported mode. Missing tools must block the corresponding claim. Verify every installed binary against its packaged bytes.

### Deep

47.22 · `scripts/verify_deep.sh:17–102`

After packaging, divide lint, licenses, nextest, hooks, grammar, traceability, SMT, IR refinement and Quint into named jobs. Preserve runtime sanitizers, CBMC, Mull, embedded, OCI, SIMD, Python, WASM and fuzz. Isolate shared targets. Compare exact cases and proof bounds. Restore any missing verifier.

### Native

47.23 · `crates/prpl-cli/tests/generated_parity.rs:74–93`, `crates/prpl-backend-llvm/tests/llvm_wasm_and_simd.rs:392–420`

Parallelize independent inputs within assigned tokens. Retain isolation, order-sensitive checks, memory modes, expected diagnostics and deterministic failure ordering. Compare full case identities across builds. Inject one failing seed and confirm both schedules expose it.

### Fuzz

47.24 · `scripts/verify_fuzz_smoke.sh:15–44`, `scripts/verify_delivery.sh:201–206`

Preserve the exact seed stream, iteration budgets, optimizer modes and independent oracle. Compare serial and bounded paired execution. Reuse the result in delivery only when all inputs match. Record separate producer and consumer evidence. Corrupt a seed, restore and replay.

### Delivery

47.25 · `scripts/verify_delivery.sh:13–358`, `scripts/delivery_evidence.sh:10–39`

Use the pinned archive CLI. Split standards, language, security, provider, hardware, examples, compatibility, benchmarks, editor, docs and service jobs. Verify every nested command and assertion. Keep all existing required cases. Record deferred physical or vector evidence separately. A fixture cannot qualify a deferred run.

### Trials

47.26 · `crates/prpl-cli/src/test_runner/native.rs:19–75`, `scripts/verify_test_inventory.py:88–125`

Evaluate suite compilation only with equivalent isolation. Keep fresh processes, deadlines, snapshots, guards and witnesses. Match every trial against VM and native results. Break one case and show isolation. Fall back to individual builds whenever equivalence fails.

### Journeys

47.27 · `scripts/verify_journeys.py:12–62`

Give CLI, native LSP, desktop, browser, container and lesson journeys private state. Require observed success text, command exit and log digest for each. Reject a zero exit without its observation. Restore the consumer and repeat.

### Http

47.28 · `scripts/verify_delivery.sh:275–288`, `benchmarks/http_ping/run.py:119–168,363–370`

Keep both builds, alternating engines, both depths, each warmup, sample curve and capped soak. Reserve CPUs including sibling threads. Exclude competing benchmarks. Reject a changed binary or missing trial. Retain failed samples and repeat the entire comparison.

### Coverage

47.29 · `scripts/verify_core_coverage.sh:5–42`, `scripts/check_core_coverage.py:47–89`

Build a fresh instrumented workspace. Compare test executables and executed names. Keep doctests, language cases, candidate CLI and book replays. Merge fresh profiles and compare covered lines and branches per crate. Preserve 85% line and 80% branch floors. Never ship instrumented objects.

### Security

47.30 · `scripts/verify_release.sh:69–78`, `scripts/verify_deep.sh:62–66`

Require matching packaged compiler, IDE security result and WASM proof. Run publishing and site input tests independently in isolated fixtures. Keep both Wasmtime and Chromium. Recover changed inputs by rerunning the affected checks.

### Reports

47.31 · `scripts/verify_release_benchmarks.prpl:17–74`, `Taskfile.yml:211–216`

Use extracted tools. Preserve dataset, parity, RSS, cap, failure modes, workloads and trace evidence. Recompute sizes and rates. Distinguish archived evidence from candidate measurement. Reject altered hashes, duplicate runs and missing spans. Recover with matching raw reports.

### Pages

47.32 · `scripts/verify_site_delivery.py:25–34`, `scripts/verify_release.sh:92–98`

Reuse the successful Stage 3 site and browser evidence only for matching source, tools, policy and published tree. Corrupt a generated file or link. Require regeneration and affected browser replays. Verify the corrected publication preview.

### Oracle

47.33 · `benchmarks/constrained_decoding/run_benchmark.py:25–26,89–101,112–160`

Run each reviewed reference through candidate check and VM in private directories. Match IDs and expected stdout. Require every reference to pass. The audited oracle accepted 80%. Report actual model evaluation separately. Missing grammar or one incorrect answer must fail.

### Sanitizer

47.34 · `scripts/verify_release.sh:103–105`, `scripts/run_c11_sanitizer.sh:9–32`

Compile the cluster transport and checkpoint fixture once in private scratch. It differs from the runtime suite. Confirm ASan and UBSan symbols and nonrecovering execution. Strip one flag in a fixture and require rejection. Repeat the instrumented run.

### Chaos

47.35 · `cluster/chaos_test.py:87–175`, `cluster/node_worker.py:34–75`

Keep a private Compose project using the exact candidate. Preserve kill, partition, healing, slow link, epoch fencing, resume and VM parity. The current kill follows a completed request. Capture an in-flight interruption and real checkpoint before claiming that recovery. Verify teardown.

### Assets

47.36 · `scripts/verify_release_assets.py:30–115`, `tests/security/test_release_assets.py:14–58`

Check manifest presence separately from platform installation. Compare exact archives, installer, native tools, examples, WASM, licenses, compiler digest and provenance subjects. Match SBOM dependencies against build inputs. Use private copies for tamper tests. Repeat final digest checks at retention and upload.

### Seal

47.37 · `Taskfile.yml:217–235`, `scripts/distribution_reuse.py:93–109`, `scripts/release_scope.py:185–193`

Require every selected outcome. Cross-check packaged jq, grep, task and VM results with raw events. Reject filtered or stale evidence. Verify revision, products and cleanup before sealing. Force a late failure and confirm no valid receipt remains for that attempt.

### Clock

47.38 · `scripts/release_stages.py:34–53`, `scripts/release_scope.py:15–17,161–179`

Measure end-to-end wall time independently. Attribute waiting, overlap, cleanup and sealing. Validate a known fork and join with resource queues. Fail a timeout even when commands eventually succeed. Repeat cold and warm runs with identical acceptance scope.

### Promote

47.39 · `.githooks/pre-push:38–51`, `scripts/release_worker.sh:243–301,374–394`

Check authorization and disabled Actions before every push. Validate main, peeled tag and assets. Simulate conflict, network delay and partial upload in local fixtures. Resume only missing identical assets. Preserve existing public bytes. Stop on divergence.

### Public

47.40 · `scripts/release_publication.py:29–71`, `scripts/verify_live_pages.py:13–54`

Verify HTTPS downloads against approved digests before running the installer. Compare installed CLI, tools, version and VM/native results. Verify the public domain, page and asset bytes. Simulate stale assets and recover. Only live evidence closes public delivery.

### Workflow

47.41 · `AGENTS.md`, `.agents/skills/prpl-standards/SKILL.md`, `docs/dev/WORKFLOW.md:168–227`

Test staged and full ownership checks, required skills, roster, commands and policy after archival. Run negative and recovery fixtures through actual hooks and the root Taskfile. Compare guide examples with installed runner behavior. Restore a missing skill and prove the check runs.

## Public proof and references

For alpha.8.6, check the [release](https://github.com/thecharge/prpl-lang/releases/tag/v1.0.0-alpha.8.6),
[checksums](https://github.com/thecharge/prpl-lang/releases/download/v1.0.0-alpha.8.6/SHA256SUMS.txt),
[installer](https://github.com/thecharge/prpl-lang/releases/download/v1.0.0-alpha.8.6/install.sh),
[public site](https://prpl.sndv.xyz/), [comparison](https://prpl.sndv.xyz/benchmarks.html) and [IDE](https://prpl.sndv.xyz/ide/).
These links identify expected destinations. They make no publication claim.
Derive future URLs from verified release identity and asset inventory.
Use explicit temporary Pages worktree permission and separate publication authorization. Keep Actions disabled.
Respect the [benchmark skill](../../../.agents/skills/lang-bench-360/SKILL.md) and its reviewed roster.
Require independent comparison evidence and a verified published comparison before tagging.
Resolve the current upload-before-Pages order in `scripts/release_worker.sh:389–393` before promotion.

The supervisor allows 90 seconds of active promotion and reserves 30 seconds for cleanup.
Share one remaining deadline across policy checks, hooks, pushes, upload, download, installation and live verification.
[GitHub Pages](https://docs.github.com/en/pages/getting-started-with-github-pages/creating-a-github-pages-site) can take ten minutes.
Record the last confirmed public state on timeout. A remote push alone cannot prove delivery.

- [Mutastic 1.5.4 order checks](https://github.com/mutastic/mutastic-rs/blob/80b631c93bf001d90a8faad7f93cc83fb7503855/crates/mutastic-core/src/order.rs#L22-L47) explain why more outer workers cannot remove serial probes.
- [cargo-mutants parallelism](https://mutants.rs/parallelism.html) and [nextest weights](https://nexte.st/docs/configuration/threads-required/) inform worker limits.
- [Rust coverage](https://doc.rust-lang.org/rustc/instrument-coverage.html) and [nextest coverage](https://nexte.st/docs/integrations/test-coverage/) explain profile and doctest handling.
- [Action and output caching](https://bazel.build/remote/caching) separates reusable work from artifact storage.
- [OpenTelemetry spans](https://opentelemetry.io/docs/specs/otel/trace/api/) and [trace context](https://www.w3.org/TR/trace-context/) describe event identity and links.
- [SLSA provenance](https://slsa.dev/spec/v1.2/build-provenance) and [GitHub assets](https://docs.github.com/en/rest/releases/assets) describe subject and release digest verification.
