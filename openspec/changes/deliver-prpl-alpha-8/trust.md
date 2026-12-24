# Stage 1. Trust

The local Trust gate passed on December 23 at 18:31 UTC. Repeat the checks after each affected change. The [stage order](combined-review.md#stage-order-and-acceptance) governs all 45 sections. Keep security review local and preserve the separate approval boundaries on hardware, publication and hosted workflows.

## Scope check

`python3 -B tests/hooks/test_alpha8_scope.py` checked all 153 report IDs and the nine-stage order against the 45-section register. It rejected missing, renumbered, displaced and feasibility-only coverage, then accepted the restored inputs. Strict OpenSpec validation passed. At reconciliation the register contained 1,501 tasks, 1,075 previously checked and 426 open. This describes recorded coverage, independently of implementation quality.

## Proof checks

On December 23, `tests/hooks/test_proof_trust.py` ran the same programs through the verified alpha.7 Linux binary and the local development CLI. The release SHA-256 was `792c781b74b2c2a637b742bd87cdbc6adc43123b46791ce1453f600d3deb6544`. All five tests failed against the pre-fix build. The five passed on `595f4774550845bdc0722999c734ee6fa7439564e16763ba36f42a9347b46cf5` with native caching off. Rerun with `PRPL_BIN="$PWD/target/debug/prpl" python3 -B tests/hooks/test_proof_trust.py -v`. Review and delivery both invoke these tests and the scope check.

| Finding | Released observation | Corrected observation |
| --- | --- | --- |
| PRF1, 1.242–243 | Reported a complete proof that a count up to 100 stayed below 20 after checking eight iterations | BOUNDED and nonzero by default. Explicit acceptance leaves the result bounded. At 30 rounds a concrete failing input between 20 and 30 replayed in the VM. Partial loop values cannot produce a false counterexample. |
| PRF2, 1.51 | Proved false under an impossible assumption on a 0–100 input | UNREACHABLE. Opening the domain at 100 produces a witness, then the corrected assertion proves. |
| PRF3, 1.244 | Counted one proved assertion in an empty block | EMPTY fails the command, including alongside a valid proof. A repaired block verifies. |
| PRF4, 1.245 | Labelled five unsupported expressions as failed without their locations | UNKNOWN with the offending source and line for text, lists, enums, recursion and variable div. A false arithmetic comparison still produces a counterexample. |

The SMT crate passed 29 tests. The five arithmetic and path tests in `scripts/verify_formal.sh` passed on linked Z3 and the repository's pinned cvc5. Cases included exact, zero, nested and incomplete loops, early returns, signed endpoints, conditional assumptions and unreachable branches. The separate formal suites passed 16 SMT checks including ten checked certificates, 11 positive and two negative Alive2 controls plus eight dual solver checks, and three bounded Quint specifications. Ownership, complexity, native format, workspace Clippy with warnings denied and the five delivery guard tests passed. These checks cover the tested fragments and revisions only.

## Test runner checkpoint, 23 December

The first run of `tests/hooks/test_runner_trust.py` captured 14 failing cases against the development CLI in `target/review.TsZHX7m9/runner-before.log`. The paired tests also check the released CLI. Native alpha.7 does run both memory backends. Its actual TST7 gap is that it drops output from a failing test, so distinct outcomes can appear identical.

The shared test plan now handles discovery, table expansion, preflight duplicate names, grouping, trial limits and comparison of tree and slab runs. The default CLI compiles prepared cases for C11. The VM runs the same plan. Selection, empty cases, duplicates and directory tests passed in `runner-v1.log`. Faulting output and time limits passed after preserving assertion expressions through PIR and resetting each deadline independently (`runner-v2.log`). Manifest mutation thresholds and the failed baseline control passed in `runner-mut3.log`. These are separate development builds.

Finish generated values and replay, unit file access, snapshots, coverage across declarations and thresholds. Recheck all cases together with both engines and the review guards. Stage 1 remains open. Work in the existing local checkout with no external publication, Actions or device access.

## Runner progress at 16:32 UTC on 23 December

The same plan now draws bounded inputs once for both engines and memory backends. The generated counterexample, seeded replay, nonzero ranges and record factory controls passed in `runner-gen2.log`. Unit file access, including indirect calls, and an allowed integration write passed in `runner-io1.log`. Missing, mismatched and updated snapshots including CI behavior passed in `runner-snap1.log`. The packaged cross-file fixture now reports four of five statements executed in `lib.prpl` and rejects 81% while accepting 80% in both engines (`runner-hits1.log`). The added unused source lowers coverage to four of six as expected. Logs in this section are under `target/review.TsZHX7m9/`. The `prpl-test` test targets passed in `runner-core1.log`. These focused results are from separate development builds.

Address ownership, complexity and lint failures in `runner-style1.log`. Verify child-program coverage, run every paired case together on a single candidate and integrate the release comparison in the local gates. Complete R1 and R21 before moving past Stage 1. Keep all other acceptance requirements and the local-only boundaries in force.

## Runner progress at 16:52 UTC on 23 December

The original two-file end-to-end example failed native execution and coverage in `runner-e2e-before.log`. Both engines now report four of four statements in `runner-e2e1.log`. A separate child with a helper, arguments, environment overrides, output and exit checks exposed an environment policy discrepancy in `runner-child5.log`. Both engines now check the child package and report six of six statements in `runner-child6.log`. The paired table and duplicate-name controls passed in `runner-tables3.log`. The 33 runner tests in `runner-coverage3.log` include the corrected positive four-of-four check and negative four-of-six E040 check. The ownership, complexity, lint and native formatting checks passed at that point in `runner-style10.log`.

`prpl test --json` now records each trial's engine and memory backend using the runtime's selection. The three-row example reported three tree and three slab runs separately in each engine in `runner-witness1.log`. The first independent inventory runs finished all 140 source files in each engine. Their diagnostic output is under `target/review.TsZHX7m9/inventory/{vm,c11}.jsonl`. Resolve the unexpected failures, classify deliberate negatives and check complete discovery in the local review and delivery gates. Recheck complexity after the JSON report work, repeat all paired regressions against a single candidate and finish the R1 and R21 checks. Stage 1 remains open. Work stays on local main with no Actions, device access or publication.

## Runner and inventory at 17:13 UTC on 23 December

The 18 runner and five proof checks passed together in `runner-qualified1.log` on the Linux release-profile candidate `9e1c7c302ddd48ff6ef14cb90967cc61509be2a307ce2794b19ec950da40f8fb`, against the alpha.7 binary `792c781b74b2c2a637b742bd87cdbc6adc43123b46791ce1453f600d3deb6544`. The runner now materializes table rows once from their actual values, checks expanded names, records standard error and fault locations, and compares execution counts from the selected memory backends. Shared arity checks resolved an incorrect overloaded call in the embedded bus tests. Test logging uses deterministic time and trace input. The standards, complexity, workspace Clippy and native formatting pass is in `runner-style17.log`. Browser examples using files were classified as integration tests. The regenerated web data passed its 34-project check.

The independent `tests/language/test_inventory.csv` has 363 expected outcomes from 140 source files, in 127 suites. In `inventory-both1.log` eight suites failed, including differences in output, native execution counts, snapshot fault lines and the test harness's handling of intentional failures. Identify and fix each cause, exercise negative controls for the inventory, integrate the runner and inventory checks in the local gates, and rerun the paired tests on one build. Keep Stage 1 open until the test, proof, differential and memory growth gates are verified. No GitHub Actions, device access or publication.

## Paired acceptance on 23 December at 17:24 UTC

The Linux release-profile binary `51d820da35399575dfa2630f1cc4a749f2a18f6ec02a40e9d9fb12a449e214c2` passed all 20 runner checks and all five proof checks against the same pinned alpha.7 binary in `target/review.TsZHX7m9/runner-qualified2.log`. Run `tests/hooks/test_runner_trust.py` and `tests/hooks/test_proof_trust.py` with `PRPL_BIN` set to the candidate. Each paired check asserts the original observation. The additional controls include a nested record with an integer predicate, singleton list elements, explicit overrides and an impossible generator. Snapshot tests compare multiline Unicode bytes and verify that a failing suite leaves new and updated snapshots untouched. The TST7 before case is the missed output difference on two failed trials described above.

| Acceptance | Candidate evidence |
| --- | --- |
| 1.226–1.229 | The native witness records compiled tree and slab trials. A seed reproduces 959 and the corrected property passes 100 trials. Bounded and nested values meet the declared checks. Two generated records vary independently. |
| 1.230–1.233 | Expanded row names and filters, direct and indirect I/O checks, snapshot creation and changes, and divergent backend results pass on both engines. |
| 1.234–1.236 | Cross-file, end-to-end child and uncalled statement counts agree. Tests check minimums against observed statements and killed mutants, reject missing measurements and exercise repairs. |
| 1.237–1.241 | Empty files, empty tables, duplicate names across files and rows, separate package names, timeouts with a subsequent passing test, directory order, missing entry, sibling errors and file recovery have paired controls. |
| 1.282 | The same executable pair covers TST1–13 and PRF1–4. These checks cover the reported reproductions on this system. |

All eight initially failing inventory suites passed a 348-trial focused comparison per engine and memory policy (`inv-echo2.log`). Corrections include native CSV test bindings, fault reporting from both emitters, snapshot source locations, explicit floating division for the JSONL mean, the declared level of conformance cases, and required empty text reaching its validator. The first expanded conformance run found that `geo` lost its memory override when resolving imports from a parent manifest. After restoring module attribution, `conf-trust-2.log` passed 167 of 167, with 141 paired results including all 14 test commands. Five fault cases still use distinct expected wording in this run.

## Engine comparison on December 23

In `runner-qualified2.log` the same release-profile candidate `51d820da35399575dfa2630f1cc4a749f2a18f6ec02a40e9d9fb12a449e214c2` completed 127 of 127 groups. The 1,054 expected trials ran independently on each of VM/tree, VM/slab, C11/tree and C11/slab (4,216 total). Four negative inventory tests passed, including changes to the execution counts and outcomes. Review and delivery run `scripts/verify_test_inventory.py`. This supports 1.246.

The next debug build aligned the five different fault messages. `conf-trust-3.log` passed 167 of 167, with 124 identical outputs, 14 identical test results, two scheduler traces and one telemetry comparison. A standalone native fault initially printed the error before buffered output from the protected region. After flushing on uncaught faults, `parity-order-build.log` shows start, reverse cleanup and the diagnostic in order, exiting 2 as expected.

`parity-traps.log` passed all 112 generated comparisons (14 families, four seeds each, two PIR modes) in 96.64 s. The six failing families include overflow, integer division, remainder, bounds, assertion and floating list shape. Each checks both streams separately and together on the VM and standalone binary. A constant fold in emitted C checks mode selection. `parity-style21.log` passed all nine support tests, including wrong and missing mode controls, workspace Clippy, ownership, complexity, length and native formatting. This supports 1.87. A separate integer-list subtraction probe (`pe5.prpl`) still differs on unequal lengths, with F003 on the VM and F009 on C11. Keep T1.2 open for Stage 4 and require the expanded comparison there.

## Collection checks on December 23

The [growth record](optimizations.md#r21-collection-growth-on-the-trust-candidate)
links the 36 raw observations for the release-profile build. The new comparison
failed on a 2.991× jump in the native integer and float lists before the arena
tail correction. It passed for both builds afterwards. The maximum measured
ratio was 2.040× on the release-profile build. Claims for the other storage
targets remain open. See `sets-build3.log` and `sets-receipt2.log`.

`sets-negative1.log` includes the pinned alpha.7 failures and rejects the
over-limit case for each of five measures on both steps, both engines and
all six workloads. It also checks missing, duplicate and malformed rows,
unbalanced slots, wrong engines and altered output. This supports 1.63–64.

`sets-values2.log` covers insertion order, repeated values, aliases, captured
and nested sets, type identity, signed zero, colliding text hashes, index writes
and allocator refusal. Four collection groups passed with VM, C11 and the
applicable sanitizer checks. `sets-binding.log` adds two passing tests for
captured indexes, writes and shadowing. `sets-allrust.log` records 256 passing
C11 library, VM and syntax tests. The release-profile build passed 11 memory
contract tests and all 167 conformance tests including 141 engine comparisons
(`sets-releasemem.log` and `sets-releaseconf.log`). These checks and the six
set measurements support 1.85–86.

The first combined run finished with its compiler digest intact. The proof probes below required another run.

## Additional input checks

At 18:02 UTC the diagnostic probes in `prf-domain-before.log` reopened 1.245.
Six fixed-width aliases accepted illegal negative counterexamples. A comparison
between two symbolic texts displayed them as integers. `prf-raw-before.log`
reproduced the latter in the solver adapter and found that a nested input
could lose a record constraint or collide with a flattened field. Both new
adapter tests failed. The revised checks require accurate type domains on
input, legal endpoint witnesses, impossible-assumption detection and a located
`UNKNOWN` when an input cannot be represented.

The corrected PIR retains input domains before type erasure. The solver
uses fresh independent symbols, sign- or zero-extends each narrow scalar
when needed and reports witnesses at the declared width. It preserves
nested bounds and declines unsupported symbolic inputs. All seven proof
checks and all 20 test runner checks passed on release-profile SHA-256
`a9e39ca720e4ffdd056858112ad53cf8adc0c8c4751d46690468d06b3d510244`
against the pinned release (`trust-release3.log`). The five affected Rust
packages passed 221 tests. `bash scripts/verify_formal.sh` passed seven
solver adapter tests, 16 dual-solver cases including ten strict Carcara
certificates, 11 positive and two negative Alive2 cases, eight translation
queries and all three bounded Quint specifications (`prf-input-formal2.log`).
This restores the evidence for 1.245.

## Local review retries

The first `bash scripts/verify_review.sh` completed on
`14b16dffdccb10b7227c51aa8ce46f252e13b7a56b97e6442f62dd8ccb66b5f5`.
After the input corrections the second run stopped in the inventory on
`examples/yesterday/main.prpl` with an invalid coverage report. The isolated
rerun produced 8 passing cases on each of four paths. All eight filtered VM
runs passed too. The initial message did not establish the cause. The
inventory now diagnoses premature memory backend divergence before checking
coverage, naming the case, trial, fields and fault codes without including
the program's output. Five inventory tests passed including this negative
control. The trial timeout and all acceptance limits remain unchanged.

The CLI option inventory also found unexercised runner switches. The
updated regression executes all five and the bounded proof option. All 24
CLI option, checker, documentation and vertical slice tests passed
(`trust-options2.log`). The CLI reference is generated with the runner
and proof guidance intact.

## Inventory and growth replay

For `trust-ast2.log` the compiler parser read all 787 PRPL files in the
checkout. The only parser diagnostics came from five intentional negative
fixtures in the conformance suite. None declared tests. Both the independent
scanner and the parser found the same 345 templates in 140 files after
removing the published mirrors. These expand to 363 reviewed cases. The new
`inventory_matches_parsed_declarations` regression passed against the ledger,
including inline tests. The runner now checks the output of 100 mixed
signed, unsigned, fractional and text samples against independent limits,
the first engine's values and the actual tree and slab counts.

`trust-local3.log` records all 1,054 expected trials per engine and memory
backend, the five inventory controls, five growth controls, four collection
groups and 36 growth points on debug SHA-256
`1bbe5caff5662baca895df22da84f302188deb81947d925e0fd9917865b60dbf`.
The largest native doubling was 450,416 to 900,720 bytes for record storage.
On the VM the largest was 27,890 to 56,890 bytes for map memory, 2.040 times.
The limit is 2.5. Local raw data in `target/delivery/growth.a9yt2nfi` has
SHA-256 `90cfc32785ea7df0af3af66e7644b88134777397bdca5d1734a9c80fa4397ab4`
for `measurements.json` and `e97f1d459a8befceb75189275cdafc4796eb941c23146b72d20de2163098f86c`
for `comparison.json`. The earlier benchmark fixture in the workspace remains
a distinct measurement with its own recorded compiler.

The release-profile CLI SHA-256
`878785d529934c5dffb5b32e630c44dda83e6be7179152c8dfa2cd7a0c5830a4`
passed 21 runner, seven proof, 11 memory and eight conformance input checks,
all 167 conformance fixtures and 141 cross-engine comparisons, plus the CLI
catalog check. See `trust-release4.log`, `trust-release5.log` and
`trust-command-catalog.log`. All 33 controls for proof results, mutation
scheduling and conformance inputs passed in `trust-controls.log`. These
figures overlap and must not be added as distinct programs.

Both the compiler-parser inventory test and the 112 generated comparisons
passed on the same release-profile CLI with identical SHA-256 before and
after (`trust-gen-release.log`). Rust and C formatting checks, workspace
Clippy with warnings denied, ownership, file length and complexity checks
passed on that test revision. The debug review ran its 20 runner cases
and generated comparisons before these two extra tests were added. Both
additional tests passed separately on that exact debug compiler as well
(`trust-mixed-check.log` and `trust-ast-gate.log`).

At 18:31 UTC `bash scripts/verify_review.sh` completed successfully in
`trust-local3.log`. Run with `CARGO_NET_OFFLINE=true` and
`PRPL_BASELINE_BIN` set to the verified extracted alpha.7 executable.
The invocation included seven proof checks, 20 runner checks, the inventory
and collection checks above, 112 generated comparisons, 1,000 parser,
1,000 Smith and 64 differential fuzz runs (`target/delivery/fuzz.fw2drAoj`).
All three individually selected Nextest regressions passed. The final CLI
SHA-256 check returned `OK`. That satisfies 1.283 for this revision.
The earlier coverage failure did not recur. Keep the diagnostics and the
runner limits in place. The stage 4 comparison still needs the entire
reported bug matrix, including the unequal integer list subtraction case.

## Recheck under parallel build load

During the next full review one receipt test hit F006 on one memory
backend (`policy-review3.log`). A trace of the same filtered test in a
temporary copy of the book package showed that three calls to
`testing.run` in a single trial repeatedly compiled identical C. The
second invocation could exhaust the 30 second limit. The limit still
applies to the whole trial.

The native fixture runner now owns one temporary executable per trial.
Every invocation rechecks the package and regenerates the C before
deciding whether to reuse the executable. Every invocation launches a
fresh process. The unit tests in `commands_build/fixture.rs` and
`test_runner/program.rs` cover edits, permission changes, independent
environments, expiration and disposal. All eight CLI binary
tests passed in `policy-image7.log`.

The filtered trace in `policy-receipt4.log` shows one build and three
executions per memory backend. Filtering still fails the separate 100%
package coverage minimum. The unfiltered book comparison returned all
240 trials per configuration (`policy-book4.log`). The 127 suite
comparison in `policy-review4.log` then passed 1,054 trials per engine
and memory combination. No timeout or coverage threshold changed.
