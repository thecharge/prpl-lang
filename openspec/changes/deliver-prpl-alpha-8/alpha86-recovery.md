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
