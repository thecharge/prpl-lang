# Alpha.8.6 recovery on 26 December 2026

See the [original findings](alpha86-audit.md), [delivery study](alpha86-delivery.md) and [open checks](tasks.md#alpha86-recovery-and-delivery).
The owner authorized release and one temporary Pages worktree. Keep every check. Time full testing separately.
Allow 120 seconds to publish a verified candidate and confirm live delivery. Keep Actions disabled.
The owner removed the two incomplete languages. Require Blood, C, C3, Odin, PRPL, Rust and Zig on all six workloads,
both variants, including independent checks at the measured size. Earlier results cannot qualify.

## Machine and cleanup

Removed 386 stale scratch directories, obsolete compiler and mutation intermediates, four abandoned build containers,
two obsolete PRPL toolchain images and three associated intermediate images. Free space rose by about 22.9 GiB
during cleanup. Other processes were active. The two current images, unrelated containers, images without a clear
PRPL owner, hardware backups, evidence and previously compared binaries stayed intact.
The checkout and /tmp share a disk. A second debug Z3 compilation duplicated work. The native dependency preparation
took 614 s under load. A separate editor check also compiled Z3. Reuse only the verified native archive.
Use a private RAM directory for disposable validation. [Linux tmpfs](https://docs.kernel.org/filesystems/tmpfs.html)
may still swap. [Cargo](https://doc.rust-lang.org/cargo/reference/build-cache.html) supports a separate target
directory. [Rust Analyzer](https://rust-analyzer.github.io/book/configuration.html) can launch independent checks.
No editor or system configuration changes.
Removed a further 19 abandoned mutation workspaces and 11 obsolete task checksums after checking for
active users. Free space increased another 4,969,963,520 bytes. The two observations total about 27.5 GiB.
They measure space available to the filesystem. They cannot establish cumulative NVMe writes.

## Working tree evidence

Local main started at 5d5bfd99. Early checks passed 373 library tests, 20 browser book examples, six distribution
reuse tests, three release scope tests, seven mutation package tests and ten qualification tests. These used
different working revisions. Repeat on the final candidate. Logs and earlier reproductions are under
../prpl-alpha-8-6-audit-5d5bfd99 relative to the repository. No release receipt follows from these checks.

The blank-line regression exposed native reads beyond an empty row. Both consumer tests passed on debug CLI
10edba8a after the fix. Follow the remaining compiler, site, distribution, mutation and public checks in 39.32–59.

## Compiler review and repeatable tests

The first pair is superseded. Both Linux release binaries had SHA-256
`2c53ccf6cb1cc4c79282608a49eb44c71faa792cc5056072ca04ec6a2014ef7e`.
Two clean Cargo targets and the verified Z3 archive took 382.386 seconds together under competing load.
The earlier timing study used a different binary and level of contention.
That pair exposed a regression in standard input. Adding a byte limit to saved streams left the
standard input reader with a zero limit. A new test failed on the first input line. Restoring the
unbounded input mode made all three modes pass for a normal line, an empty line, a final line and EOF.
No timings, site traces or archives from the superseded pair qualify the replacement.

The corrected Linux release builds matched in 193.358 s under load. Their SHA-256 is
`c0e70b3f1e20ac132b4bb3569cd6ad0f7980a0f536a36f0f4216970b2eb2f536`.
The two pairs ran with different levels of contention. Their times do not establish a speedup.
The working results below combine the earlier audit with checks replayed on the corrected pair.

| Area | Evidence and limits |
|---|---|
| Syntax and expansion | Restored the arena, ART and scanner APIs removed since alpha.8.5. Checked cross-block token state and the public modules. The ordinary lexer already used span scanning. No evidence that it routes all input through the restored scanner. |
| Types, diagnostics, package and configuration | Checked all 60 catalog lookups and 570 pairs of examples and levels with alpha.8.5. The public archive digest matched the GitHub release. Alpha.7 has its own pin and negative cases. A test rejects a moved tag or older baseline. |
| PIR and optimization | The tiler now restricts the transformations to the supported exclusive, independent nests. Dependence and inclusive-loop controls exercise rejection. The stack and bounds counts in prpl-opt still measure opportunities. No measured reduction in emitted instructions follows from those counts. |
| Proofs and LLVM | CLI verdicts cover a false and a true contract. Unsupported or empty proof domains must fail closed. Direct LLVM rejects unsupported bodies. The standalone refinement checker and superoptimizer lack evidence of general production use. They cannot certify the optimizer. |
| Native, VM and standard library | Independent row identities include UTF-8, CRLF, a blank line, no final newline, invalid partitions, saved streams and direct loops. Both numeric search cases return the first match. Native optimized and unoptimized output matched the VM. The earlier debug inventory ran 1,061 trials on each of four configurations in 687.816 seconds. |
| WASM, scalar providers and GPU | 816 scalar cases passed on each of Linux VM, C11, optimized C11, LLVM and Chromium WASM. WebGPU used SwiftShader. This is software execution. The IDE passed 22 checks. Its 36 projects include the task runner with a real task list. Native book regeneration produced 30 files from 25 passing cases. |
| Tests, CLI and delivery | A concurrent debug relink invalidated the catalog compiler identity after 1,208 of 1,209 workspace tests passed. No tests were skipped. Keep the failed run. Use immutable compiler paths when two Cargo profiles share a checkout. Recheck the catalog independently and require fresh full qualification. |
| Packaging | The task runner rejected failed cleanup and honored false guards in task and command positions. The [Task guide](https://taskfile.dev/docs/guide/conditional-execution) defines these semantics. Bash and PowerShell fixture upgrades, failures and repair passed. The clean Linux bundle still needs independent verification. |
| Remaining targets | No general claim of cross-target equivalence. The browser JIT supports only part of the book. Fresh hardware, external integration, formal, coverage and complete mutation evidence are separate. No board was touched. |

Use the same candidate for all release checks. Keep the executable, its SHA-256 and the reports together.
Reproduce with `PRPL_BIN` set to the absolute path and `PRPL_COMPILER_SHA256` set to the digest above.

```sh
python3 -B tests/hooks/test_alpha86_regressions.py
python3 -B tests/hooks/test_candidate_cli.py "$PRPL_BIN"
python3 -B scripts/verify_language_book.py "$PRPL_BIN"
python3 -B scripts/verify_test_inventory.py
python3 -B tests/hooks/test_execution_capture.py
node --test web/test_web.mjs
node web/test_book_engines.mjs
```

The test list supplements the mandatory local review and distribution workflow. A local comparison used
`verify_compatibility.baseline`, `compare_diagnostics` and `compare_examples`. The timing portion still needs a quiet host.
Keep stale packages out of dist. The old 0dffcc62 package was moved into the audit directory for comparison.

## Rechecks on the corrected build

* Repeated the alpha.8.5 comparison across 60 diagnostics and 570 source and level combinations.
  The check uses both compilers on both source revisions. It checks acceptance and diagnostic compatibility.
* Recreated the four site recordings. All five scalar targets passed 816 cases each. Verified seven local HTTP
  requests, three trace trees, two TCP calls, checkpoints and resume, three execution slices, five worker
  runs and eight memory runs. All 20 recording tests passed. The guide uses the new trace IDs.
* The Linux installer exercised all four binaries, real project downloads from the local bundle,
  a new project and the gateway. The earlier gateway failure was a transient TCP reset. A reset can
  lead to a retry. The test requires two consecutive refusals and rejects reopening after refusal.
  The six HTTP flow tests passed in 34.172 s.
* The release VM finished all eight yesterday cases with both memory policies. The debug inventory had
  an F006 in the logo case under concurrent compilation. A separate debug replay also hit F006 in a
  different case. No time, step, coverage or trial limits changed. Require a complete rerun.
* A mutation worker test relied on a 250 ms sleep. Under load both processes executed without overlapping
  in that interval. Both workers now signal arrival inside the changed branch before the first can leave.
  The test requires two separate executable roots and overlapping timestamps. All six pipeline tests passed.
* Two IDE example checks, 14 CLI checks and the 25 book cases passed on the corrected build.

## Local acceptance evidence before committing

* Clippy with warnings denied passed. Nextest completed all 1,209 workspace tests, zero skipped and
  12 slow, in 926.100 s. Including Cargo preparation, the command took 940.514 s. Formatting and
  Cargo deny passed. The tier scan found tests at each required level in all six subsystems.
* The two Linux archives matched byte for byte with SHA-256
  `45fee08f4a86f6713f5eee73ea3ad9f9e397792f0cc8faf4c2bd467adff09eeb`.
  Building and testing the two archives took 630.366 s. The browser install, gateway, monitor,
  embedded example results and station replay passed. These archives were temporary install probes.
* All 129 suites passed on debug CLI `a9e50010`, with 1,061 trials per engine and memory policy.
  The next check exposed a baseline error. Historical growth receipts, order capture and the word
  operator fixture use alpha.7. Release compatibility uses alpha.8.5. Six growth checks and nine
  word operator checks passed after separating their identities. Both old CLIs fail candidate checks.
* The expanded line tests include empty partitions and more shards than bytes. Both consumers return
  rows in source order. The first byte of a row determines its partition. Invalid shard numbers or totals
  yield no rows for an existing regular UTF-8 file. The VM reads the whole file for a partition.
  The current tests establish row parity on those fixtures. They do not establish bounded VM memory.
* A new independent fixture covers all 16 sort and search operations with 24 output assertions, two
  invalid operations and valid recovery. VM, ordinary and optimized native, LLVM, V8 WASM and the
  freestanding host adapter passed. No hardware run. The VM dispatches both radix entry points to the
  same sort routine. The output checks cannot prove parallelism or instruction selection.
* Coverage cleanup now removes only the owned directory. The failure test preserves a second run's profile
  under both default and explicit scratch paths. All 25 delivery tests passed.
* Docker replay took 1,250.079 s. Seven languages completed both variants of six tasks. Each row
  ran against independent reference outputs, including full inputs. The 84 rows have 252 input checks
  and 1,120 timing samples. Twelve harness tests and three release report tests passed. Every chart
  and the tables regenerated from the samples. The site adds keyboard navigation and zoom layout.
  CPU pinning did not isolate the machine from the review. W4 uses different sharing models and has
  no comparative ranking. Ratings and effort estimates are separate from measurements.
* The portal first navigated away on Tab and Enter. Then the browser reported 11 layout and skip-link
  failures. The report and meter now have skip links. Narrow screens wrap the cards and meter controls.
  All 90 HTML pages passed at 320, 390 and 1,440 pixels at 100% and 200% zoom. All 22 browser tool
  tests passed. The VM executed all 20 book lessons. The JIT executed two and rejected 18 explicitly.
  The site check verified 747 files, 78 Markdown documents, 36 IDE projects and zero broken links.

The immutable release rehearsal, mutation report and public verification remain separate gates.
A passing local test cannot authorize a missing gate. Do not publish until the complete run succeeds.

## Follow-up to 6d3f75e2

The actual root task failed before mutation testing. A text key used integer indexing in the native runner.
The packaged tests had no root environment. Reproduced F003 at line 283 with a nested task and the
root environment. The runner now uses board lookup and quotes each shell assignment. A nested override
retained its literal dollar sign and apostrophes. A failed command still exits unsuccessfully.
The corrected runner rejected a dirty checkout in preflight. The review caught a changed example while
the site copy was being rebuilt. Repeat the complete review after synchronizing them.

The updated Linux archive pair supersedes the earlier packaging result. Both have SHA-256
`6c600c3d635ab5c82884d4325c8bb5e3e3aabd575a79ed0ee16a8e299a033d25`.
The included prpl-task and the runner used for measurement both have SHA-256
`daa6f7c8c17a9f2fa00b7d6f1a2ae16289b0320b27994ba1a33d0d88a13e6b96`.
Five task delivery checks passed, including rejection of a different executable.
Both runners used isolated caches. Each listed the same three task names, ran all 50 initial tasks,
repeated no work on a hit, ran only task 7 after input 7 changed and returned 16 distinct worker messages.
All warmups and 120 timed runs checked outputs. Listing compares task names only.
The samples and peak process RSS are in [the runner comparison](../../../benchmarks/prpl_task/taskfile_bench.json).
These measurements do not establish parity for the full Taskfile language or total parallel memory use.

## What failed at 527d639d

The full task reached mutation testing on a clean checkout. Preflight passed. The supervisor stopped
the campaign at 1,185.338 seconds, leaving the last 15 seconds of the 20-minute budget for shutdown.
Of 962 selected changes, 348 were caught and one failed to compile due to unsigned subtraction.
The remaining 613 lacked a result. The release rehearsal did not run. The report directory is
`target/qualification/rust-mutations/527d639d5fdbd0257122cc27bb8c6d627a1d68f3/campaign-t3g9vkxo`.

The C11 baseline used 163 seconds to build and 722 seconds to test 176 cases. Its two test slots
started some of the slowest native tests last. The standard library finished 322 cases before
the CLI group started its baseline. The CLI group ran 357 tests with no skips in 581 seconds after
building. The VM group never started. Other review work shared the CPU. These timings describe
this run only. Formal checks passed on this revision, including 16 solver checks, 11 positive
and two negative IR cases, eight paired solver queries and three bounded Quint specifications.

After shutdown two orphan directories used 7.8 GiB of temporary memory. Both were removed after
checking ownership and open files. The driver now keeps worker copies under the supervisor's private
directory. Baselines can use the group's CPU allowance before the individual workers start. They
schedule long suites first. Individual mutations still try quick tests first. The harness checks
the order, full baseline count, isolated scratch, failure cleanup and intact unrelated files.
The 20-minute limit, skipped-test rejection and mandatory full mutation inventory remain in place.

## Focused compiler review after the timeout

* Two previously missed changes reproduced in a 12-change C11 library run. One accepted a text
  parameter in a separate unit. One inferred a valid index interval for an empty exclusive range.
  The new controls caught both and accepted the unmodified compiler.
* A diagnostic run selected 359 changes in unit splitting and unboxed code generation. Only the
  unboxed test module ran in this screen. It caught 248, missed 61 and could not build 50.
  This does not imply 61 failures across all suites. For example, two changes to splitting
  already had tests in the separate units module. The old call checks matched helper definitions
  even after removing a call. New assertions check the generated function body, typed arguments,
  invalid inputs, runtime fault paths and interval endpoints. Replaying all 61 under both modules
  initially caught 59. Swapping integer and float operations still passed. Checking the actual
  arguments caught all 61 on the next replay in 56 seconds. This diagnostic cannot qualify a release.
* One older change replaced bitwise OR by XOR on distinct bits. The two expressions give the
  same result for every input there. No output test could distinguish them. The feature selector
  now combines all enabled flags by set union, so sorting and searching can independently request
  the same runtime without arithmetic addition. The test checks the empty set, 13 individual
  imports and a combined import with shared dependencies. Queue operations now have direct tests
  for ordinary loop reclamation and guarded writes.

Use the real release driver on the new commit. Old compiler and benchmark hashes above identify
earlier measurements only. Keep the candidate private until the complete checks succeed.

## Updated runtime selection

The [nextest scheduling guide](https://www.nexte.st/docs/configuration/test-priorities/)
explains why slow cases can delay a successful suite. The [cargo-mutants guide](https://mutants.rs/using-results.html)
distinguishes weak tests from equivalent behavior. We did not add exclusions. Mutation counts
change with the code. The revised runtime and queue screen selected 22 changes where the old code
had 34. It caught 20, rejected one at compile time and timed out once. The timed-out log showed
the expected queue assertion failure before the rest of the library timed out. A fresh nextest
run rejected all four queue changes, including that one. Neither run authorizes publication.

The two independent builds took 221.316 seconds together. The release CLI SHA-256 is
`2d3d50b634213a90475c0bf09ab47582e19fe8642369feb02c934d58f8476908`.
The matching Linux archives have SHA-256
`139c60472adc37833492ead1329d8778726884d079da145cc0bebfdcfc4af06b`.
The archive and installation checks took 421.207 seconds under shared load.
All three release regression groups passed. The scalar counts matched the earlier five sets
of 816 cases. All 28 recorded examples were recaptured and validated. The first page check
rejected the old trace table. Updating the table from the new recording restored 20 capture
and four math checks. The review pinned to the earlier compiler was stopped during value
parity. Start every review check from the beginning with the new compiler.

## Current local checks before qualification

The fresh review passed 1,061 trials in each of four modes across 129 suites.
The solver checks passed, including 16 adapter cases, 10 hole-free proofs and three
bounded Quint checks. The review continues beyond these checks.

The seven complete language runs took 1,132.574 seconds on a shared machine.
The 84 combinations cover six workloads and two modes per language. The run recorded
252 correctness checks and 1,120 timed samples. The raw data regenerated the tables
and charts. See the [actual comparisons](../../../lang-bench-360/RESULTS_TABLE.md) for
different sharing rules and limits on ranking.

During playback, the retry example first showed one worker active despite a limit
of two. The page expects a recording showing two. The first recording remains in the
local audit under `recovery/execution-retry-peak1.json`. A full recapture showed two
with the same example results. Both outcomes are possible under a limit. The site uses
the second illustration. No assertion changed. The refreshed site passed playback,
the book engine checks, 22 web tests and 90 pages at three widths and two zoom levels.
A clean build matched with no broken links. All 11 OpenSpec items passed strict validation.

Moving two new tests into a dedicated module kept the existing file size rule intact.
Both passed there. Count coverage from a fresh run on these final test files.
The mutation supervisor now owns the temporary worker folders even after cancellation.
The scheduling test checks execution order and test counts. A passing full campaign,
rehearsal and live checks are still required.

## Diagnostic coverage

The instrumented workspace, differential and book checks ran in 28 minutes 3 seconds.
The overall command failed. Diagnostics covered 2,668 of 3,198 lines (83.43%).
The 85% rule requires at least 2,719. The two largest gaps were dependency failures
and soundness messages. Another 64 missed lines handled testing diagnostics.
Seven new integration tests check the actual error codes, file positions, causes,
repair instructions and replay information for package and test failures.
All seven passed with `cargo test --locked -p prpl-diag --test failure_reports`.
This targeted result does not replace a fresh workspace measurement.

## Findings after bb1742cd

The two-group qualification on bb1742cd passed both baselines. C11 and related packages
took 156 s to build and 352 s for 410 tests. CLI and related packages took 187 s to
build and 512 s for 582 tests. The built-in catalog alone took 510 s. Temporary
compilation in three more C11 copies took 208–219 s each. Two compiler workers
selected a historical sanitizer test that recompiles the conformance suite. The first
of those two was still running after 410 s.

The supervisor stopped this campaign after 1,189.297 s including cleanup. It completed
311 of 950 mutations, caught 290, could not build 19 and missed two. There was no
result for 639. This is fewer completions than in the previous 349/962 run.
The two schedules had different inputs and competing work. The cleanup left no
private mutation folder. The machine had nearly exhausted its swap space. Do not
repeat that eight-worker schedule under the same load.

Both missed changes replaced the text from `vm_budget`. The eighth diagnostics
test requires both quantities and units. A runner test checks that only the matching
step or time limit has the combined message. A different fault code, time limit or
message stays distinct. The focused regression and all eight diagnostics tests passed.

The catalog now assigns each example once to at most four workers. Each execution
still creates a private workspace and cache. Results are collected by index.
The test still checks the executable digest before and after the entire inventory,
the rejected cases, output and documentation. The [nextest thread budget](https://nexte.st/docs/configuration/threads-required/)
reserves its slots during baseline runs. Local unit tests now precede expensive
historical conformance hints when present. An inconclusive prediction still
requires the full package. All 35 scheduling, history, package and qualification
tests passed. The larger campaign remains a separate requirement.

### Additional compiler review

The direct LLVM library accepted four examples that Zig rejected after lowering.
Boolean equality used 64-bit operands for a one-bit value. A small float rendered
as `3e-8` was rejected as an integer. The names `entry` and `t0` collided with
a label and a register. The emitter now uses positional names, exact floating-point
bits and matching operand and result types. See the [LLVM language reference](https://llvm.org/docs/LangRef.html).
A linked C caller checks all Boolean combinations, a decimal boundary and a sum.
The normal CLI C-to-LLVM path uses separate code.

An isolated diagnostic used `cargo mutants --Zmutate-file`, one fresh Rust test
executable per edit, and the same dependency libraries. The initial local tests
caught 94/116. After checking signature exclusions, labels, floating instructions
and unary operations, the isolated run caught all 116. Seven LLVM unit tests passed
in the real workspace. This diagnostic is independent of the release campaign.

The VM gave false for `0.0 == -0.0`. Both native modes gave true. The fix shares
the VM set comparison key across scalar floats, packed lists and quantities. It
keeps NaN normalization and the original stored bits for ordering. Tests check
unit identity, set membership, both signs, nonzero values and total ordering.
All four end-to-end regression groups passed in the debug compiler. Remaining
cross-platform behavior, including NaN comparisons across all targets, is open.

## 27 December follow-up

A longer developer review exposed a wrong completion mark on PKG8 (task 1.254).
The debug review stopped after 64 minutes 42 seconds in `test_project_rules.py`.
Release CLI `09612b16` reproduced all 28 failed assertions. Fourteen were accepted edits to
the application itself, from both the member and workspace directories. The other fourteen
were a leftover output after a build should have failed. The earlier test reused a single
output path. The app had no dependent package. Its public API did not change.
The lock recorded that API and dependency trees. It never checked the app body.

The workspace now records a separate `source_sha256` for each named member's manifest
and package-local PRPL files, including tests. Both ordinary commands and frozen resolution
check the root list. Keep the public API fingerprint separate. Generated files such as
the build trace do not count as member source. The root lock takes precedence over a stale
member lock. Older workspaces must run `prpl lock` once. The new optional field in
`LockedRoot` means external Rust callers constructing it directly must provide that field.
The checks cover the package loader's source set. They do not cover every possible external input.

All four workspace tests passed with the replacement in debug and release builds.
The regression changes a private operation, requires refusal, refreshes the lock and
verifies the new value. The original matrix still requires E033 for all 42 edited cases.
The Rust test uses a workspace without any dependencies. It checks the source digest
against a separate tree hash and distinguishes a test file from build output.
All 61 package tests passed. Seven LLVM tests passed after extracting integer instruction selection.
The superseded review also passed 6 package, 7 observability, 8 storage and 2 size tests
in separate invocations. Its differential tests passed 12 seeds and GEMM.

### Run isolation and cleanup

The earlier coverage run took 1,189.770 seconds. Diagnostics reached 2,802/3,198 lines (87.62%).
The input check found a change before completion. It withheld the receipt but exited zero.
Such a change now fails the stage. A new test changes an input during execution, checks that
neither version has a receipt, then requires a stable rerun. All three stage cache tests passed.
A fresh full run is required. The ad hoc LLVM mutation screen above predates the refactor.

Removed 55 MiB of stale test binaries, generated screenshots and intermediate files.
An unused cache from the reverted compiler-cache experiment accounted for another 4,924,387,328
bytes of observed free space. Eleven terminal packaging folders and eleven temporary installations
accounted for about 290 MiB. All 22 passed manifest checks before removal. The scripts now remove
their own temporary folders on exit. The household browser test cleaned up after an induced
compiler failure and a successful run. Explicit archive screenshots go to the delivery directory.

### Replacement release build

The superseded `09612b16` compiler had matching builds and archives. Its seven-language run
finished in 964.434 seconds. Neither this run nor any earlier timing qualifies the correction.
The replacement clean pair took 214.416 seconds combined under load. Both SHA-256 values were
`4b4e02160ef51daf57483a6395684e47ab8f02c500157a61d5824dacd86887e3`.
Both files compared equal. All four regression groups passed. The initial review of this change
used debug compiler `3870c55cbd23b536750a495c8e21adbc9fbafc6a235f99f9c107ee60c4e83746`.

### Assurance follow-up

Both Linux archives had SHA-256
`532940a731b2734991adc8b7ae1409a3c7bdd35524a68d21750fea8e8dc155aa`.
The installation and command tests passed in 530.257 seconds including both package builds.
The task runner still had digest `daa6f7c8` and passed five tests. All eight catalog checks passed
in 155.09 seconds. The terminal installation passed 21 direct and five installed checks with
a fresh build of its private dependencies in RAM. The whole terminal check took 616.600 seconds.
It left no staging folders after success. An induced packaging failure also left no stage.

The matching compiler passed the regression groups, 816 scalar cases on each of five targets,
20 recording checks and four math evidence tests. The GPU evidence uses a software adapter.
Increasing the worker demo from 10,000 to 50,000 samples allowed observable overlap in the
recording. Measured peaks were 1, 2, 3 and 2 for the retry. The browser still checks actual
overlap. A larger workload can still hit a step limit. Formal checks passed in 47.496 seconds
including seven arithmetic tests, 16 solver checks, 13 IR cases, eight paired solver queries
and three Quint specifications.

A test child cleared its environment and wrote an instrumented profile directly to the package
directory. Two previous profiles matched the two earlier coverage runs. These files changed
the coverage inputs. The third run stopped for repair. The child now preserves only the LLVM
profile path alongside its synthetic fixture. The test-only source is excluded from release builds.
The stale profiles were removed. The next coverage run must pass with unchanged inputs.

The first review of the corrected workspace ran 129 suites with one failure. In the debug VM,
the blank-frame example passed on tree and exceeded its limit on slab while six workers competed.
The same VM cases passed in 66.687 s on that debug executable and 46.719 s on release separately.
The inventory now starts the whole affected suite before the other workers, and consumes every
future through the same checks. A forced failure and recovery verify rejection and trial totals.
All six runner inventory tests passed. No budget or assertion changed. The new review uses
`7966155deab88ca29649d599d4785efae4e92a5d889f466bce2b79ecfc515182`.

### Candidate checks before the next campaign

The fourth coverage attempt found an old CLI test accepting the literal `0000` for the
package API hash. The corrected test requires E033 and unchanged bytes before regeneration,
then checks the resulting real lock with the original success assertion.
All 23 tests in the three affected CLI integration suites passed.
The subsequent review verified 1,061 trials in each of four engine and memory combinations
across 129 suites, including the scheduled search example. This is one part of the full review.

The [comparison](../../../lang-bench-360/RESULTS_TABLE.md) took 1,237.541 seconds for
seven languages, six workloads and both variants. All 84 rows have verified full-size results.
The raw file contains 252 correctness checks and 1,120 timings. The host also ran other checks.
The report and site have identical raw data. All 12 harness and three comparison tests passed.
A stale chart failed the comparison before site regeneration, as expected.

The cleanup change invalidated the terminal source receipt. The installed client was repackaged
using the current PRPL build and the local libghostty-vt 1.1.0 library. Five installation tests
passed. Each of four new scripted replays timed 160 prompts. At 80 columns, p99 was 20.17 and
17.54 ms for one and four peers. At 160 columns, it was 18.61 and 16.56 ms. No live agent ran.
The report and its source archive passed three data checks and keyboard navigation at three widths.

The fresh site has 747 files, zero broken links, 78 Markdown documents and 36 IDE projects.
All 90 pages passed layout tests at three widths at 100% and 200% zoom. All 22 browser tests
passed with no skips. Book and replay tests passed. The browser JIT still rejects unsupported lessons.
All 11 strict OpenSpec validations, staged-input controls, formal cases and targeted local publication
checks are separate from rehearsal. Complete coverage, the full developer review, the timed mutation
campaign, the distribution rehearsal and public release still require final evidence.

## Timed campaign on 27 December 2026

Revision `7698fb7fe66ee1a69dd0c4f457648341d296b0ad` passed the pre-commit checks.
The transport fixture and stale-lock test needed two lint corrections before that commit.
The interrupted coverage process left one profile directory behind after a child exited late.
It was removed after confirming the group had ended.

The new run used two groups, three workers each, and 14 logical CPUs.
Both groups passed their entire unmodified baseline. One built in 175 s and ran
502 tests in 501 s. The other built in 162 s and ran 499 tests in 231 s.
The grouping put both heavy native suites on one side at these package counts.
The first three LLVM builds alone took 196, 280 and 288 seconds
on separate workers. These durations overlap. The median LLVM change took 2.09 s including testing.
[Cargo-mutants](https://mutants.rs/build-dirs.html) uses separate build directories.
Additional workers can spend more time on repeated compilation than they save.
High CPU use coincided with zero swap-out in one three-second sample.
RAM storage approached its limit, with roughly 1 GiB available at times.
This sample does not measure total storage writes.

The deadline stopped the campaign after 1,189.278 s including cleanup.
Of 1,035 selected mutations, 458 were detected by tests, 68 failed to compile,
12 were missed and 497 had no completed outcome. Work folders were automatically removed.
The partial report is under `target/qualification/rust-mutations/7698fb7fe66ee1a69dd0c4f457648341d296b0ad/campaign-2_pg4trx/`.
The two groups and their signed result cannot be reconstructed by combining separate runs.

### Test repairs for 39.40, 39.42 and 39.47

Two proof mutations reversed the public result flag or accepted a comparison with one
potentially overflowing operand. The new [proof tests](../../../crates/prpl-backend-smt/tests/solver.rs)
check the public result, counterexample, both operand orders and recovery.
Ten loop optimizer mutations survived the previous checks. The new
[optimizer tests](../../../crates/prpl-opt/tests/polyhedral.rs) check colliding writes,
dependent reads, a safe arithmetic expression, and both sides of the last safe tile boundary.
They inspect loop order and the actual transformation count. The large bounds are never executed.

All four new tests passed on the unchanged implementation.
Replaying the exact 12 missed changes with cargo-mutants caught all 12 in 132.735 s.
The fresh baseline passed all 60 tests. Each failed change names one of the four new tests.
The local companion archive is `recovery/proof-optimizer-replay.tar.gz`.
These tests do not change compiler behavior or establish publication readiness.

### VM acceptance and extended review

A diagnostic run exercised exactly the 497 remaining names in groups of 238 and 259.
Their fresh baselines passed 305 and 398 tests. They took 978.179 and 1,032.244 seconds
concurrently. Both groups together caught 422 changes, rejected 47 at compile time and missed
28 in the VM. Across both runs, comparing names with multiplicity gave the exact original 1,035.
All 115 compiler errors named the affected file. Of 880 detections, 874 reported failing tests.
Six changed recursive search functions overflowed their stacks in named search tests.
None of these results can replace a passing timed run.

The [VM partition test](../../../crates/prpl-vm/tests/io.rs) now checks complete ordered lines
for disk and virtual inputs. It covers aligned and split boundaries, UTF-8, blank lines, CRLF,
negative and zero inputs, extra partitions, empty content and no trailing newline.
A host scan must also finish within three seconds. The normal run took about 20 ms while idle.
A test-only counter checks that packed float comparisons stop reading after a mismatch.
The set tests check that unsigned and floating keys use no string storage.
These three storage mutations retained some correct results through a slower fallback.

The first exploratory replay included 16 extra structure-field deletions outside this diff.
Eleven survived in testing context propagation, integer formatting, transaction snapshots
and search results. They remain open for separate investigation. Three partition mutations timed
out before the scan deadline was added. A fresh replay of the release changes detected all 28
and all three new indexing mutations in 268.284 s, without timeouts. The release inventory now has
1,038 changes. See local companion archives `remaining-497.tar.gz`, `recheck31.tar.gz` and
`recheck31b.tar.gz` under `recovery/`.

The developer review passed in 4,431.666 seconds. It used the pinned debug executable
`7966155d` from before the later test additions. It included 23 engine checks, both type
review groups, project rules, package, observability and storage tests, and 12 differential
seeds plus matrix multiplication. The final executable checksum matched. The release binary
remained identical to `4b4e0216` after two new clean builds in 233.513 seconds.
All four release regressions and four project-rule tests passed again.

### Reducing repeated work

Two fresh LLVM library builds used four CPUs each during unrelated testing.
[Cargo's dependency override](https://doc.rust-lang.org/cargo/reference/profiles.html#overrides)
reduced cold build time from 234.290 to 191.983 seconds with a higher disk footprint
of 900 versus 853 MiB in RAM. Both runs passed eight tests. This is one paired observation.
The override applies to mutation dependencies. Release flags, workspace assertions, overflow
checks and per-worker incremental directories stay separate.

Multi-group testing now builds locked vendored OpenSSL once inside the timed campaign.
Workers link only the [specified static installation](https://docs.rs/openssl/latest/openssl/).
Verification checks the vendored marker, both static archives, the headers and all installed
file hashes. Tests reject a changed, writable, missing or linked file. A fresh build took
55.57 seconds under load. A separate worker passed eight LLVM tests. The build output confirmed
static archive paths and headers. The executable had no dynamic dependency on libssl or libcrypto.

The scheduler now separates CLI and C11 on the first two available groups even for a small CLI diff.
The new fixture failed before the change and passed afterwards. The copy stage omits ignored
archive and tool directories if no tracked file matches the rules. A failed build now needs
a compiler diagnostic in the affected file. A failed test needs a named failure in the package.
Report verification also checks individual log hashes. The campaign still has a 20-minute limit.
All 44 scheduling, package, history, qualification and pipeline tests passed.

### Results on 5dd24498 and rehearsal fixes

The full timed mutation run passed in 1,047.195 seconds. Two groups used 15 logical CPUs.
Baseline results were 409 and 599 passed, zero skipped. Named failures caught 923 mutations.
The compiler rejected 115 with errors at the changed files. No misses or timeouts.
All 1,247 coverage inputs matched after the final commit. Coverage passed in 911 seconds.
The VM had 59.96% branch coverage. The five core thresholds do not apply to the VM.

The first rehearsal stopped at 771 seconds. The differential fuzzer needed an explicit
compiler path. The second started with the independently reproduced release CLI and its digest.
All 1,241 tests passed, including the complete deep stage. Packaging then stopped on spelling.
The workflow guide had one finding and the task runner had 47 identifier findings.
Both failed runs cleaned up their owned containers. Neither reached publication.

The deep stage now selects and verifies the compiler for fuzzing. A checked input list includes
the compiler, sources and seed files. Preflight also runs spelling before mutation.
The two mutation groups limit worker copies according to available temporary space.
Removed an obsolete CBMC loop override for an absent function. Unwinding checks remain on.
The guide and example fixes passed spelling on 78 documents and 207 examples.
The rebuilt runner passed both memory policies. The old timing data correctly failed the
binary check. Fresh measurements, all five delivery tests, 36 IDE projects and 90 portal pages
passed. The new runner SHA-256 is `2c06c50eca2e054e467f157472dfd04733cc83e5988a8cb67c63bcfb87221170`.
The new candidate needs its own timed qualification and complete distribution run.

## 27 December 2026 release recovery

The candidate must place in the first three on each comparable optimized workload with no median regression.
W4 has different sharing models. Show both series without a cross-language rank.
Use the normal first speed section of the 360° report. Do not mix host probes into release figures.

### Comparison

The Docker image, hardware and verification vectors match between these two recorded runs.
All times below are optimized medians in milliseconds.

| Commit | W1 | W2 | W3 | W5 | W6 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1618c1e0 | 31.707 | 15.907 | 8.756 | 0.150 | 8.386 |
| 72a8f075 | 33.629 | 17.017 | 9.868 | 0.122 | 9.129 |

The first run ranked 1, 2, 2, 1, 1. The second ranked 1, 6, 6, 1, 5.
The published alpha.8.5 comparison omitted W6 and measured startup differently.

### Local verification

Two independent release builds matched SHA-256 `349da8ad66a7509e69005c72f1ef1a1b378f99abca0cf3e612044aca2b4f914a`.
The previous digest `fcc365b3` covers the implementation before extracting the local radix input check.
The final LLVM release link removes debug data and unused sections. Both link regression checks passed.
The full first run remains separate from the final compiler measurements.
Reuse competitor samples only when their full inputs and harness match.

- The native suite passed 125 library checks, 11 algorithm and boundary checks and two streaming and JSON checks.
- The graph index built 25,860 nodes and 120,222 edges. Five index checks and four CLI graph tests passed.
- The WebAssembly suite passed 15 tests. The browser displayed 17 ordered hyperedges for the payment example.
- The scalar evidence covers 816 cases per provider on five engines and eight WebGPU methods on SwiftShader.
- The examples cover 16 slice, worker and memory runs, seven HTTP requests, three traces and two TCP cases.
- The first automatic worker recording peaked at two active lanes. The new recording reached the required three.
- All 20 replay tests passed. Browser checks covered keyboard controls, error recovery and five viewport widths.

### Release boundary

Recheck the generated report against raw samples, source digests and compiler identity after the matrix finishes.
The earlier mutation bundle for `72a8f075` recorded 55 surviving and 38 uncovered query mutants.
Run fresh verification on clean main. Passing focused tests cannot substitute for mutation, formal and distribution checks.
Keep GitHub Actions disabled. Only use the authorized temporary Pages worktree during publication.

### Final local result

At 12:44:43 UTC all 84 Docker rows and 1,120 timed samples passed comparison validation.
The final run measured all 12 PRPL variants and retained the six unchanged competitor series from the preceding full run.
A prior mutation campaign remained active on CPUs 12–15 during timing. Its original affinity was restored afterwards.
The first chart at `benchmarks/lang-bench-360/VISUALIZATIONS/report.html` matches the regenerated report.

| Mode | W1 | W2 | W3 | W4 | W5 | W6 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline ms | 682.017 | 28.566 | 13.013 | 5.437 | 0.250 | 22.086 |
| Optimized ms | 48.977 | 14.871 | 9.747 | 5.072 | 0.164 | 11.122 |

The five ranked optimized variants placed first. W1, W3, W5 and W6 exceeded the stronger comparison medians.
Optimized W2 shrank from 1,650,248 to 139,464 raw bytes compared with 1618c1e0.
Its stripped size increased from 137,400 to 139,464 bytes. Baseline rebuild times remain elevated.
Release rejected. Investigate runtime retention and rebuild latency and repeat qualification on a quiet host.

### Production recheck on 27 December 2026

The original 349da8ad comparison remains a rejected candidate. The independent audit matched 42 chart rows and 84 values on port 8081.
Its 72 competitor rows matched the preceding run. Alpha.8.5 has a different W5 timing boundary and no W6.
Use 1618c1e0 and 72a8f075 as additional references. Keep both modes and exclude W4 from cross-model ranks.

- **54.1 and 54.13.** SQLite profiles in `target/recovery86/digest-before` showed 68.272 ms for warm C11 compilation despite four object hits.
  The LLVM path returned without writing its graph. The 1f417855 probe recorded 7.937 ms and 2.985 ms for these two warm passes.
  Across ten unprofiled W2 rebuilds, the baseline median fell from 76.910 to 17.520 ms. LLVM took 12.593 ms.
  Linux now reuses a checksummed SHA-256 measurement in the private native cache. The key includes inode and change timestamps.
  Proofs and profiles still measure the running image directly. LLVM also keys on the resolved host tool and bypasses PGO reuse.
  Keep these diagnostics distinct from the final matrix.
- **54.2 and 54.3.** Host W1 baseline dropped from 252,160 to 218,520 bytes after removing unused text dispatch and release sections.
  Loop-local predicates keep their caller's object. The edit test exercises caller invalidation, an unchanged helper and recovery.
  W6 uses one pointer origin for direct and checked list access. All four W3/W6 generated programs passed strict C diagnostics.
  The W3 baseline varied from 9.520 to 10.291 ms in two probes. The reference is 9.854 ms.
- **54.5.** The W1 timestamp delimiter check reduced the paired diagnostic median from 33.030 to 28.249 ms.
  All three vectors and 36 additional records with four timestamp widths matched the independent Python model.
- **54.6.** The SQLite index had 25,892 nodes and 120,358 hyperedges at the affected-crate check.
  Its dependency query returned C11, LLVM, SMT, CLI, LSP, query and WASM web. Five delivery graph tests passed.
  All six CLI graph tests passed, including a busy writer, corruption recovery, a changed executable and cache bypass.
  The rebuilt WASM and JS matched both previous browser artifacts in web/pkg.
- **54.7 and 54.8.** All 491 workspace library and binary tests passed with no ignored tests.
  Workspace Clippy passed. The direct formal suite passed seven adapter tests, 16 solver checks and ten certificate checks.
  IR validation recorded eleven positive controls, two negative controls and eight dual-solver checks. Three Quint models passed.
  The clean-checkout gate remains pending. Logs are under `target/recovery86` in `units54.log`, `graphfix.log` and `formal-direct54.log`.
- **54.12.** Twenty harness tests passed. Old cache entries lack payload receipts. A clean Docker matrix is required.
  The earlier local comparison correctly failed release validation after the harness changed.

### Independent build 5d742adb

Two clean builds matched byte for byte at 13:13:55 UTC.
The digest is `5d742adbb2584488807957b251ff9be2c926b0cac72603b22c92e60cc9bc7752`.
See `target/alpha86-independent.0FgNB3Vg/build.log` and the following files under `target/recovery86`.

| Evidence | Observed outcome |
| --- | --- |
| native54.log | 94 integration tests passed across 12 suites, including VM parity, Cranelift conformance, LLVM, browser, WASI and WASM-lite. |
| security54.log | The candidate passed the security gate, all 21 STRIDE cases, IDE checks, package publication controls and site input tests. |
| books54.log | Example formatting passed. All 14 candidate CLI tests and nine book tests passed. 25 lessons generated 30 files. |
| execution-54.log | Three slices, five worker scenarios and eight memory scenarios matched. Peak active lanes for limits one, two, automatic and retry were one, two, three and two. |
| requests-54.log and stages-54.log | Seven HTTP requests, three trace trees and two TCP cases passed. All 20 capture tests passed. |
| math-54.log | The five providers covered 816 cases each. Eight WebGPU methods passed with SwiftShader. |

The full offline Docker run started at 13:15:33 UTC with cache reuse disabled after the local tests stopped.
The previous report is preserved in `target/alpha86-independent.0FgNB3Vg/prior`.
Verify every row before replacing the local site. Recheck mutation, coverage and rehearsal on the clean revision.

### Independent matrix completed at 13:24 UTC

For compiler `5d742adb`, the Docker harness recorded 1,120 timed invocations across 84 variants. No cached timings were used. The independent evidence is under `target/alpha86-independent.0FgNB3Vg/completed` and the comparisons are in `target/recovery86/owner-gates-5d742adbb2.json`.

| Mode in ms | W1 | W2 | W3 | W4 | W5 | W6 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline | 569.772 | 23.244 | 9.049 | 4.720 | 0.177 | 11.402 |
| Optimized | 34.686 | 12.461 | 8.471 | 4.434 | 0.162 | 6.185 |

Every comparable optimized rank was first. Baseline ranks were 1, 7, 1, unranked, 1 and 3. W4 uses different sharing models. W1 and W4 recorded eight active workers. Both modes improved on W3 and W6. All 12 raw, stripped and compressed sizes were lower than 1618c1e0. Every optimized build and rebuild improved against that reference. Some baseline rebuilds remained slower. Release was rejected for W1 above 31.707 and W5 above 0.150 and 0.122. W5 startup methodology changed since alpha.8.5.

The normal site build passed 748 file checks, seven comparison tests and five browser widths. At port 8081 the first chart matched 42 rows and 84 measured bar lengths and the report matched the generated bytes. The browser replay and hypergraph controls passed. This evidence covers only this compiler.

### Follow-up qualification

The LLVM package path now shares C11 hardening. The two paths passed all four environment tests and seven SQLite graph tests including changed policy, restored policy, bypass and profile integrity. The earlier LLVM W5 executable omitted package sandbox setup. Preserve it in every subsequent run. Native text slices now agree with VM descending method ranges and embedded zero bytes. Three parity cases passed on LLVM and sanitized C11 with reverse bracket slicing preserved.

The W1 filter change improved the paired host median from 26.657 to 23.829 ms in 24 samples. The reference vectors, variable widths and 2,400 combinations matched. This is diagnostic only. Seven cache tests and toolchain fallback passed in `restore55.log`. Workspace Clippy, formatting, native formatting, ownership, complexity, 450 reviewed readers, 47 standard modules, five graph tests and workspace hygiene passed. The reader changes cover subprocess test inputs, candidate selection and removal of the package version fallback.

### Independent protected candidate, 13:34 UTC

Both clean builds produced `0a750a20e5aa63feb9e9f846d0bc13919ccd8b5518fab8b36cd49f49cd964215`.
The second run measured all 12 PRPL variants afresh. Input and payload validation confirmed that all 72 other rows match the previous uncached run. See `target/alpha86-independent.zViJaZcS/followup.p84142FM/{build.log,benchmark.log,audit.log,completed}` and `target/recovery86/owner-gates-0a750a20e5.json`.

| Mode in ms | W1 | W2 | W3 | W4 | W5 | W6 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline | 556.114 | 21.495 | 9.291 | 5.261 | 0.238 | 10.523 |
| Optimized | 30.152 | 12.442 | 7.858 | 5.068 | 0.191 | 6.634 |

All comparable optimized ranks were first. Baseline ranks were 1, 7, 1, unranked, 1 and 3. W1 and W4 used all eight workers in each mode. W5 failed both median comparisons against 1618c1e0 (0.185 and 0.150) and 72a8f075 (0.229 and 0.122). Keep publication blocked. All other comparable medians beat both revisions. All raw, stripped and compressed sizes improved against 1618c1e0. Every optimized build and rebuild improved too. Baseline W1, W4 and W6 cold builds took 10095, 1663.9 and 1509.7 ms against 8282, 1572.1 and 1305.7 ms. The W3 baseline rebuild took 17.4 against 15.7 ms.

Local evidence under `target/recovery86` includes the following checks.

- `unit55.log` and `native55.log` passed 491 workspace units and 116 tests across 15 focused suites. None were ignored.
- `security55.log` passed the candidate gate. `runtime55.log` passed 29 host and five ARM controls. Both CLI hashes match in `target/delivery/runtime-mutations.json`. `mull55.log` scored 81 percent.
- `formal-direct55.log` passed seven adapter cases, 16 solver checks including ten strict certificates, 11 positive and two negative Alive2 cases, eight dual checks and three Quint models.
- `books55.log` passed example formatting, candidate CLI and language book checks. The four captures for this compiler regenerated the measurements and passed 20 replay tests.
- `graph55.log` indexed 25,904 nodes and 120,421 edges. The SQL report lists 39 formal entries and 21 STRIDE controls. It still lists 50 lint findings, five security pattern hits and six environment reader paths. Indexing success alone does not clear these findings.
- `pages55.log` passed the Pages dry run with 748 files, no drift and no broken links. The 20 harness and seven comparison tests passed. Chromium validated all 42 row positions and 84 values at port 8081. At 320 pixels the existing layout hides the bars. At four larger widths the bar lengths matched. Hypergraph and replay checks passed.

No public tag, upload or site deployment. A local commit is required for the clean mutation and rehearsal checks. Never publish this candidate with a failed W5 comparison.

W5 diagnostics in `target/recovery86/sizeprobe/w5hex` covered 20 native binaries with 159 dynamic cases each and ten VM sources with seven cases each. Hex conversion via bytes, formatted text and direct indexing increased size without a consistent startup gain. None was adopted. The pre-commit prose check rejected one word in the cache documentation. The source and its generated copy now use the approved wording.

### Clean checkout 74d0a749 and follow-up work

All commit hooks and preflight passed. The full local run stopped at the mutation gate after 712.503 seconds. See `target/recovery86/verify-all-74d0a749.log`. No release rehearsal or publication ran. The two C11 batches caught 457 of 527 mutations. LLVM caught 102 of 116. SMT caught 15 of 22. Query caught 139 of 168. Optimizer batches caught 71 of 96. The CLI declaration inventory omitted the W1 regression. Four language server tests failed before mutations. The runner requires complete evidence and rejects skipped mutations.

The new W1 inventory entry agrees with the independent scanner across 371 cases and the compiler parser. The first 177 targeted checks passed in `repair56.log`. A separate probe in `target/recovery86/renamed.rs` reproduced stale counterexample names after changing sender to receiver. Disabling reuse restored the correct name. The new key covers the complete lowered obligation. Tests exercise a changed assertion, renamed variable, disabled cache and recovery.

The database contained 588 lint matches, but the Markdown reported only 50 because a display cap was applied before counting. The five security patterns refer to negative controls in tests. Six Python graph tests passed after lifting the report limits. Five graph storage tests passed in `query56.log`, including a driver rejecting a large write before reading its input. The driver now finishes before its diagnostic is interpreted.

### Post-gate repairs

The LSP reproduced all four independent package failures with and without caching. Its query previously used counts where the linked program, dependency errors and spelling facts were needed. The corrected path restores the structured quick-fix data on reopen. Both modes passed all 69 language server checks, including independent reruns of the failing cases. The new WASM IDE module passed the 22 web tests and the policy, import, starter and registry checks. Its size increased from 4,996,952 to 5,049,564 bytes. Keep this distinct from the sizes of compiled PRPL applications.

The targeted optimizer batches at the previous release base caught 68 of 68 and 28 of 28 mutations with no exclusions. See `target/recovery86/prpl-opt-defaults.json` and `prpl-opt-remove-conditional.json`. These local results do not authorize a release. The expanded LLVM checks, compiler profiles, cache recovery and solver edits passed in `llvm56.log`. Workspace Clippy, 453 reviewed configuration readers, ownership, file lengths, complexity, native format and backend parity passed. The next step is a fresh matrix, candidate receipts, browser validation and clean verification.

### Rebuilt 27 December 2026 after solver and editor fixes

Both clean builds under `target/alpha86-independent.PYXU7q0L` produced compiler SHA-256
`9416e7db2e92ae70323d17b0a329dfe862d7d82c31e05ad9395344ca34c63937`.
The matrix covers 84 variants. All 12 PRPL rows were measured again. The 72 unchanged peer rows
matched the earlier full run. Each PRPL executable matched the corresponding 0a750a20 build byte for byte.
Treat timing changes between those two sets as variation. The result digest is
`4cc9327dd6f7fe2de11f4a0aa739fcabe98abc456efc6a0d2bd2d675d75fad3d`.

| Workload | Baseline ms | Rank | Optimized ms | Rank | Optimized ms at 1618c1e0 | Optimized ms at 72a8f075 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| W1 | 554.091 | 1 | 30.638 | 1 | 31.707 | 33.629 |
| W2 | 20.999 | 7 | 12.590 | 1 | 15.907 | 17.017 |
| W3 | 9.237 | 1 | 8.093 | 1 | 8.756 | 9.868 |
| W4 | 4.351 | — | 4.280 | — | 4.383 | 4.066 |
| W5 | 0.167 | 1 | 0.168 | 1 | 0.150 | 0.122 |
| W6 | 10.878 | 3 | 6.185 | 1 | 9.129 | — |

The owner gate in `target/recovery86/owner-gates-9416e7db2e.json` still fails W5.
W4 uses different sharing models. All comparable baseline medians improved. Every raw, stripped and
compressed PRPL application is smaller than at 1618c1e0. W1 and W4 baseline cold builds and the W3
baseline incremental build remain slower against that revision. Keep both package policies enabled.

The local chart passed Chromium checks at five widths. The Pages dry run verified 748 files with no
drift or broken links. Logs under `target/recovery86` include `pages56.log`, `native56.log` (508 unit
and 146 integration tests), `security56.log`, `runtime56.log` (29 host and five ARM controls), and
`formal-direct56.log` (solver checks, certificates, IR refinement and three Quint models). No release
or public site deployment. Repeat full qualification on a clean commit.

The full inventory verified 1,062 trials on each of VM/tree, VM/slab, C11/tree and C11/slab across 371 cases. See `inventory56.log`.

### Clean checkout 718566cc

The 748-file Pages dry run and preflight passed. The full gate failed after 1,211.012 seconds,
before rehearsal. The CLI worker reached 22 of 26 test binaries when the mutation deadline stopped it.
The log is `target/recovery86/verify-all-718566cc.log`. LLVM caught 116/116, SMT 22/22, optimizer 96/96
and VM 113/113. C11 caught 517/528, the editor 245/247 and query storage 161/165. One of 23 browser
mutations would not compile. Keep it open even though the runner displayed 100% on the other 22.

The next changes add cache write failures, missing paths, sanitizer selection, editor level changes
and SQLite diagnostic controls. The scheduler now starts CLI with the first C11 group. All 13 scheduler
tests passed. The original 20-minute budget and full set of required mutations stay in force.

Host diagnostics used the previous compiler with Zig 0.14 under load. These measurements do not
replace the Docker results with Zig 0.17.1. In `target/recovery86/builds56-t01uw236`, W1 native
compilation took 16,652.096 ms from a cold toolchain, 3,287.827 ms after populating the toolchain
with an empty PRPL cache, and 1.445 ms with a PRPL hit. W4 took 2,331.420, 2,398.642 and 1.337 ms.
The executable digest agreed for all three builds of each workload.
[Zig documents building and caching musl](https://ziglang.org/learn/overview/).

In `target/recovery86/boot56`, a small initial tree page avoided one mapping and matched 26 dynamic
input checks. It saved 8.641 and 4.283 microseconds in two paired launch experiments, but added 144 bytes.
It remains a diagnostic only. Across 1,000 instrumented W5 launches the median privilege, Landlock,
seccomp and main durations were 0.641, 5.741, 30.678 and 17.533 microseconds. These are individual
stage medians, excluding process startup. Preserve the [privilege requirement](https://docs.kernel.org/userspace-api/seccomp_filter.html)
and [Landlock ABI check](https://docs.kernel.org/userspace-api/landlock.html). The kernel can
[compile attached filters](https://docs.kernel.org/networking/filter.html).

### Clean compiler pair e035698b

The independent release builds in `target/alpha86-independent.kPZ469qi` agreed on
`e035698b447d0fb8b7193f1ec908e1e3ddb108222c5600a649b9e0ba94cb6ec3`. All 12 PRPL variants
were built and timed again. The 72 peer rows matched verified inputs. Docker results SHA-256
`d890e6e68933a2aa6927c8f66a1efa37d6c041ec3c516d2cdff088bdd646b3aa` contains 1,120 samples.
The first chart on port 8081 passed five widths with all 42 row positions and 84 values checked.
The normal 320 px layout shows the numbers without bars. W4 uses a different sharing model.
The independent checks include 20 harness and seven comparison tests.

| Workload | Baseline ms | Rank | Optimized ms | Rank |
| --- | ---: | ---: | ---: | ---: |
| W1 | 592.226 | 2 | 31.997 | 1 |
| W2 | 21.552 | 7 | 13.324 | 1 |
| W3 | 9.497 | 1 | 8.101 | 1 |
| W4 | 4.327 | — | 4.296 | — |
| W5 | 0.213 | 1 | 0.172 | 1 |
| W6 | 10.593 | 3 | 6.358 | 1 |

The benchmark executables are identical to the last pair on all 12 SHA-256 comparisons.
Omitting 110,853 bytes of unused frame source did not establish a build time improvement.
W1 baseline built in 10,703.3 ms and W4 in 1,699.5 ms. All raw, stripped and compressed sizes
were smaller than at 1618c1e0. See `target/recovery86/owner-gates-e035698b44.json`.
Optimized W1 and W5 failed the 31.707 and 0.150 ms targets. W5 also missed 0.122 ms.
Baseline W3 and W5 missed 9.438 and 0.185 ms. Do not tag, publish or replace the public site.

The changes passed 516 unit and 147 integration tests. Four CLI tests initially failed to write
to the read-only Zig cache. All 14 CLI unit tests passed using writable build storage.
The new browser module is 5,049,551 bytes. The browser suite, seven request captures, three trace
trees, two TCP flows, execution, math, host and ARM runtime, STRIDE, solver, IR and three bounded
Quint checks passed. The first Pages check caught an outstanding report review. The portal output
matched the generator and Chromium audit. After recording the review, the dry run passed on all 748 files.
See `target/recovery86` logs with suffix 57 and the independent Chromium report.

The complete 371-case inventory passed 1,062 trials on each VM and C11 engine with tree and slab storage. See `inventory57.log`.

## Release decision after the W5 result

The owner approved carrying nonessential performance regressions into beta if W5 placed first.
The first chart on port 8081 shows W5 first at 0.172 ms optimized and 0.213 ms baseline.
All five comparable optimized ranks are first. W4 remains unranked.
This decision supersedes the earlier timing holds for this candidate only.
[Beta tasks 6.3 and 8.3](../deliver-prpl-beta/review/alpha86-performance.md) retain the original targets,
including the open work from 54.14 and 54.22. The older faster measurements remain in the history.
The release still requires clean verification, both mutation engines, rehearsal and live checks.

The full run at `98dd4965` indexed 26,007 nodes and 120,709 edges. Preflight passed.
The mutation gate failed after 1,188.733 seconds. The CLI covered 206 tests in 15m59s
and completed three of 79 mutations before its last progress message.
C11 had a surviving cache owner error and a sanitizer timeout. The browser graph return mutation
could not compile with the binding macro on the host. See `target/recovery86/verify-all-98dd4965.log`.
No release or Pages publication occurred.

The browser export now applies the binding macro on WebAssembly only. The host retained the
same function body. All 23 mutations were caught with no withdrawals in `wasm-mut58.json`.
Both browser outputs matched the existing site assets byte for byte. The port 8081 report
matched the portal file at SHA-256 `28580b9c9d6a4bf05ce2b95c0ec515e10be63dd8c1c737765a92d0d3b36afe5b`.
Workspace unit tests passed 516 cases before two further CLI unit tests. The CLI then passed
16 unit and three focused profile tests. Ownership, complexity and workspace Clippy passed.
The new tests cover cache directory metadata, sanitizer selection, failed output, empty traces,
indexed source nodes, pass durations, sample counts and compliance diagnostics.
Independent boundary cases use isolated workspaces in the existing bounded pool.
The next step remains full verification on a clean commit. Only verified matching receipts can be reused.

## Timed release pipeline at 3adea9b8

The full task took 1,202.185 seconds and failed at bundled mutations. See
`target/recovery86/verify-all-3adea9b8.log`. CLI caught all 79 mutations after running
211 tests and ordered replay in 15m37s. C11 caught 279 of 279 in the first group,
including the earlier cache owner and sanitizer failures. In the second group 251 of
259 were caught. Eight timed out in runtime source selection and driver flags.
A separate compiler build overlapped that group. Repeat without a competing build.
LLVM caught 116 of 116 and browser WASM caught 23 of 23. Seventeen groups reused 1,029
verified results. There are 1,526 signed results in 21 complete groups. Conventional
mutation testing and rehearsal have yet to pass. Retain all operator and time checks.

The fresh release build matched both independent compilers at `e035698b`.
All 816 scalar cases passed on five targets, with eight additional WebGPU runs of 8,193
cases each. Only the LLVM fixture source hash changed in the new report.
Four scalar evidence tests and seven language comparison tests passed. The report at
port 8081 matched the generated file. Pages dry run passed on all 748 files with zero drift.
See `target/recovery86/math-59.log` and `pages59.log`.

A nonexistent SQLite writer dropped release and mutation timings. Use the existing
hyperedge writer and retain measured runs when replacing the static index. Timings
provide diagnostics only. A packaging subshell now contains the per-run clock
samples. Later checks keep their original cache fingerprint rules.
The measurement driver uses the reviewed previous release pin. The conventional
runner assigns packages once across its two active groups, avoiding a second cold wave.
The seven focused test files in `target/recovery86/test-*-59.log` passed 52 cases.
Keep the full campaign clock and all source, tool, inventory and test checks.

## Bundled Cargo replacements on 27 December

At `ad1e75f4`, `target/recovery86/verify-all-ad1e75f4-b.log` records 1,785 successful Mutastic cases.
SQLite dependency closures enabled authenticated reuse of 1,526 cases. The full remaining C11 group passed all 259.
Cargo had two package groups but still rebuilt individual replacements. Only 82 of 1,643 finished within the shared timer.
The unmodified controls passed. The incomplete results contained 69 detections and 13 compiler rejections.
No release receipt was issued.

Tasks 54.41 through 54.44 introduce independent Cargo builds for pristine tests and switchable replacements.
The release requires the original diff inventory, test names, current tools and policy, and authenticated results.
Attribute each compiler rejection to its exact edit. Require two activated failures between passing controls on the same executable.
Record confirmed detector names and timings in SQLite. Bind each lookup to the full replacement and crate dependency fingerprint.
Timings may change test order only. Missing, changed or interrupted evidence cannot approve a release.

The diagnostic in `target/recovery86/build60/persistent.log` covered 18 crates and 74 source files.
Both builds listed 1,299 tests across 158 harnesses. The compiler rejected 210 replacements and built 1,433.
All nine opaque iterator outcomes matched standalone rustc. An interrupted diagnostic recorded 606 confirmed detections.
It exposed an equivalent bitwise replacement on disjoint masks. Test FRAME and PLOT separately.
The clean compiler in `target/recovery86/verified60/release/prpl` matched the independent builds byte for byte.
The 30 focused runtime and CLI tests in `target/recovery86/focus60.log` passed, including generated parity and server output counts.
All five source graph tests passed. The local Pages dry run checked 748 files with zero drift or broken links.
Hashing the same 137,983,912-byte test executable took 3.396 seconds before dependency optimization and 80.51 ms after it.
Both runs returned `7891e8d4d43274ad27593fbea88a0284bd86dd664696f145d522d0fd88f4cc1f`.
These diagnostic measurements cannot qualify a release. Task 54.45 still requires the timed candidate campaign.

## Tasks 54.46 and 54.47

The Cargo gate retained one confirmed detection on a clean fixture rebuild and independently verified
the compiler rejection. The cold run authenticated zero prior detections. The warm run authenticated
one and prohibited any fresh detection. The combined gate passed six tests and qualification passed
14. Four cache tests covered interruption, transitive dependency edits, malformed and forged records,
unstable binaries and recovery. The pristine control suite passed eight tests. The concurrent startup
test required both workers to observe the same clock and propagated the Cargo error.
The 606 earlier diagnostic observations remain scheduling hints. Only signed checkpoints qualify for reuse.
Task 54.45 still requires the complete timed run and both signed inventories.

## Alpha.8.6 release exception and restart checks

The release owner approved six Mutastic timeouts for v1.0.0-alpha.8.6 only on 2026-12-27.
The group 0 C11 report for f0a87930 had 274 named catches and six timeouts.
All six occurred in crates/prpl-backend-c11/src/cross.rs with SHA-256
`cdd31372357e961788359b0230425bd7c2955446f33b7d8f259fd5bb32f07d22`.
The corresponding IDs had named detections in the earlier ad1e75f4 report.

| Line and column | Operator | Replacement | ID |
| --- | --- | --- | --- |
| 130, 9 | return-value | true | m1716a933 |
| 130, 9 | return-value | false | m5020b695 |
| 130, 23 | logical-connector | && | ma42237bb |
| 134, 9 | return-value | None | maad27033 |
| 138, 51 | logical-connector | \|\| | md63adb10 |
| 276, 42 | logical-connector | \|\| | m109fd9d4 |

Keep these cases in the inventory and report any exception separately from confirmed catches.
A survivor, absent case, uncovered site or failure of another check blocks release.
The exception expires with this version. Rerun these sites under the normal requirements for the next release.

The prior Cargo baseline exited 124 when seed [9, 9, 1, 2] exceeded the 30-second compile limit.
The isolated build took 14.407 seconds and produced the expected cleanup order and F004.
A clean baseline remains mandatory. The new build restart cache keeps one signed pair of builds.
It restores private copies only after authenticating the inventory and every file.

The eight focused Python suites passed 66 checks in target/recovery86/final62-*.log.
These include the real offline build restart, fixture corruption, partial controls and version expiry.
The original C11 report retained 274 confirmed catches and exactly six named exceptions in validation.
The Git helper recovery test, CLI security fixture and both Git package integration suites passed.
The native preparation probe compiled and ran successfully. Task 54.50 requires the full candidate.

## Rust mutation waiver

On 2026-12-27 the release owner expanded the six-site decision to the remaining Rust mutation campaign for alpha.8.6.
This supersedes the requirement to finish both Rust engines for this release in tasks 54.40, 54.45 and 54.50.
Record the full Cargo and Mutastic inventories as waived, with no passing score.
Bind the signed decision to the candidate, predecessor, workspace manifest, lockfile, crates, runtime, tools and policy.
The ordinary test suite, runtime mutation checks, security, formal, benchmark, package and Pages gates remain mandatory.
Use the normal Rust mutation requirements for the next release.
The 15 qualification tests and 11 distribution reuse tests passed. The candidate compiler checked the release status script.

## Installed quickstart

The package check at 48b2c4b9 rejected the published version commands because its fixture ended at the PATH export.
The browser test now checks the README and guide independently, installs into fresh homes and checks the four tool identities against the archive version.
Running web/test_install_quickstart.mjs with the verified alpha.8.6 Linux archive passed the vector replay, starter, native build, LSP and browser completion checks.
The prose check passed for 68 files.
