# PRPL alpha exit and beta readiness review

13 December 2026 · Local revision `491479d32301dd29dd7b6f89fc0350a8c3c1a3cb` · Linux x86-64 alpha.1 · Review only

**PRPL already supports useful end-to-end work.** The next milestone is a repeatable, verified path from an example to delivery.
A developer can install the compiler, run a service, audit a workspace and build native tools.
The strongest results deserve prominent examples with their measured limits.

| Working path | Evidence worth keeping | Next alpha test |
| --- | --- | --- |
| [Bounded data](runtime-bench.md#bounded-collections) | A native ring kept 100 entries over five million pushes. GNU time reported 264 KiB throughout the size sweep. | Repeat across actual allocators and cancellation paths. |
| [HTTP service](runtime-bench.md#live-http-server) | Both PRPL engines returned the expected responses on 3,612 live requests. The Go reference matched on 1,806 more. | Add TLS, concurrent clients, failure and durable writes. |
| [Package management](workflow-bench.md#package-resolution) | All 29 package tests passed. Frozen locks caught a changed shared dependency in [4 to 512 packages](workflow-bench.md#package-graph-scale). | Carry the same policies through a single workspace lock and signed consumption. |
| [Daily tools](workflow-bench.md#spelling-and-safe-edits) | Eleven seeded spelling fixes converged. The formatter, snapshots and E003 repair all recovered correctly. | Preserve symbol identity and prove every selected test actually ran. |

**Start with the [65-case acceptance suite](acceptance-suite.md).** It maps the language, tools, examples and delivery to the existing release stages.
The [scenario register](scenarios.csv) and [surface inventory](surface.csv) define what to count.
The [replay notes](replay.md) preserve actual benchmark inputs. A proposed test is still open until its evidence exists.

**Finish the language and its supported workflows in alpha. Reserve beta for polish and repeated qualification.**
The priority labels below set the order of work within alpha.
The [beta benchmark](beta-benchmark.md) defines how to measure the result across all 72 requirement headings.

PRPL’s strongest idea is making the same small program explain its inputs, failure cases, resource use and invariants.
The typed scanner demonstrates why that matters.
The next milestone should make those promises survive the journey from a browser experiment to a shipped executable.

## What should hold the release

The review found **38 gaps, including 23 P0s**. Start with cases that look successful to the user.

- Native execution returns zero for 6 metres plus 2 metres. The VM returns 8 metres.
- A function declared to return an integer passes checking and returns text on the VM.
- Changing one JSON character to its equivalent escape lost all 8,324 matches in the compiled scanner.
- An unavailable worker produced a successful zero-row report after 177 seconds.
- A named port type accepts 70000. Both execution engines agree on the wrong answer.
- Both engines run a private function that the checker rejects.
- The browser calls a false invariant proved after 32 trials. The CLI finds the counterexample.

All 307 workspace tests passed. Seven of 167 frozen expectations failed, including the private call.
The [coverage table](verification.md#evidence-by-workload) separates local results from missing qualification across the 23 workload groups.

**Performance depends on the task.** Under equal 14 MiB limits the compiled scanner took 3.57 seconds versus 12.86 for streaming jq.
Both finished all three 1 GiB runs. Changing one constant moved the PRPL build median from 7.8 to 706 ms.
The general PRPL query tool took 4.865 seconds versus 0.419 for jq on a 32 MiB compound filter.
These are shared-host medians. Publish both workloads with their commands and output checks.

| Read next | Question answered |
| --- | --- |
| [Acceptance suite](acceptance-suite.md) | How can the same example become a regression test, scaled benchmark and release rehearsal? |
| [Runtime and service results](runtime-bench.md) | How do tree and slab behave under pressure, and how does HTTP compare with Go? |
| [Workflow measurements](workflow-bench.md) | What happened during installation, package resolution, delivery, spell checking, testing and debugging? |
| [All 223 catalog entries](effects.md) | Which built-ins and members reached a real effect, and when did a test give misleading assurance? |
| [Language contracts](contracts.md) | What broke across 262 checks and paired executions, including all 74 core members? |
| [Matched benchmarks](comparisons.md) | How do compiler, execution, memory, worker limits and search compare with peers? |
| [Data integrity](ingestion.md) | When do the scanner and distributed worker lose records? |
| [Exact benchmark inputs](fixtures.md) | Which programs, inputs, commands and measurement choices produced these numbers? |
| [Language and developer experience](language.md) | How would I use PRPL, and where does its model break down? |
| [Measurements and comparisons](benchmarks.md) | How fast are the actual tools, and how can someone reproduce the comparison? |
| [Documentation and website](experience.md) | What happens when readers follow the public instructions? |
| [Release evidence](release.md) | What would close each existing beta requirement? |
| [Verification ledger](verification.md) | Which local checks passed, failed or missed a defect? |
| [Program timings and 1 GiB run](workloads.md) | What did 47 programs and a full-size scan cost? |
| [Benchmark protocol](beta-benchmark.md) | What should the beta team repeat for each candidate? |
| [Requirement index](requirements.md) | Where does each existing and proposed requirement fit? |

## Decision and gap register

These priorities are review recommendations. They do not change the [proposal](../proposal.md), [design](../design.md) or [21 tasks](../tasks.md).
OpenSpec reported 0 of 21 complete. All existing acceptance requirements still apply.

P0 means a wrong result, misleading assurance or blocked core journey.
P1 covers remaining alpha obligations and significant gaps in the supported experience.
P2 covers the final teaching journey. Each row names the proposed owner and the observable exit condition.

| ID | Priority | Finding and impact | Proposed owner and acceptance test | [Suite cases](acceptance-suite.md#case-register) |
| --- | --- | --- | --- | --- |
| [01](language.md#named-constraints) | P0 | A named integer constraint silently accepts an invalid port. | Checker and runtime. Direct and named bounds agree through assignment, calls and imports. | B02a |
| [02](language.md#package-boundaries) | P0 | Check rejects a private call. Run and build execute it. | CLI and packages. Every entry point rejects the fixture before execution with E002. | B03a |
| [03](language.md#text-and-arithmetic) | P0 | The same uppercase conversion changes output between VM and C11. | Runtime. Publish one Unicode contract and compare exact bytes on every supported engine. | B05a, B06a |
| [04](language.md#verification) | P0 | The IDE calls a false statement proved. Empty mutation sets score 100%. | Verification. Distinguish sampled, proved, refuted, unknown and unmeasured outcomes in UI, JSON and gates. | B10c, B10e |
| [05](language.md#package-boundaries) | P0 | A verified workspace lock fails its frozen member build. | Packages. Build offline from root and member, then reject a modified dependency. | B12b |
| [06](experience.md#first-program) | P0 | The quick start leaves the scaffold. Its passing test covers no production statements. | CLI and docs. Start outside the checkout and detect an intentional greeting regression. | B10c, B12g |
| [07](experience.md#learning-path) | P0 | The public CSV lesson fails its own test tier. | Book and IDE. Launch all chapter links in fresh sessions with fixtures and expected results. | B14b, B14c |
| [08](benchmarks.md#compatibility) | P0 | The JSON tool returns success on malformed input and silently changes common query results. | Tools. Produce the documented value or a clear nonzero failure. Count every dropped record. | B20b, B21a |
| [09](release.md#service-contracts) | P0 | Native HTTP and SQL can return synthetic success. Beta assigns taint errors to a coverage code. | Stdlib and checker. Separate mocks from real effects and agree on diagnostics before freezing APIs. | B15b, B16a, B16b |
| [10](release.md#conformance) | P1 | Seven frozen cases fail. Some encode superseded behavior. | Language maintainers. Reconcile all seven explicitly and replay both engines against versioned expectations. | B01b, B05a |
| [11](language.md#execution-and-resources) | P1 | Parallelism, memory ceilings and trace interchange exceed the evidence shown to readers. | Runtime. Show overlap, allocation accounting, recovery and trace ingestion separately. | B07a, B08a, B09c |
| [12](experience.md#learning-path) | P1 | Levels, error examples, target commands and native fault locations disagree. | Tooling and docs. Replay literal commands and navigate from each failure to the correct source line. | B11a, B13b, B14a |
| [13](experience.md#website) | P1 | Mobile navigation buries content and squeezes the editor. | Web. Read, edit, run and recover at 320 and 390 CSS pixels. | B14b |
| [14](benchmarks.md#publication) | P1 | Historical scanner results and executable sizes describe different builds and workloads. | Benchmarks. Tie every number to an artifact and a reproducible comparison. | B21a, B21b |
| [15](release.md#delivery-and-debugging) | P1 | The platform matrix, native debugging and signed index still need end-user evidence. | Distribution. Install, resolve, rebuild offline and debug on the declared matrix. | B12h, B13b, B17b |
| [16](release.md#hardware) | P1 | Object files and CPU results stop short of device qualification. | Targets. Record each required physical run and numerical comparison. | B18a, B19a |
| [17](release.md#external-validation) | P1 | Reference solutions and a protocol cannot establish learner or model outcomes. | Research. Publish both pinned model runs and five learner sessions. | B22a, B22b |
| [18](release.md#release-decision) | P1 | The last gate needs a coherent evidence set for one candidate. | Release. Tie all checks, docs, binaries and studies to the candidate revision. | B17c, B23a |
| [19](experience.md#one-example-worth-finishing) | P2 | Readers must assemble the flagship workflow from unrelated lessons. | Developer experience. Follow one evolving program from a bad row to a measured native tool. | B14a, B22b |
| [20](verification.md#what-green-checks-missed) | P1 | The stdlib registry, lookup and public guide disagree. | Library and docs. Account for all 24 modules and verify every advertised operation. | B06b |
| [21](verification.md#what-green-checks-missed) | P1 | Four WASM inputs vanish from the reported denominator. Release and debug README generation differ. | Verification. Freeze the expected inventory and regenerate with the exact packaged compiler. | B01b, B14a, B14c |
| [22](release.md#delivery-and-debugging) | P0 | The documented macOS hello cross-build fails on an undeclared C function. | Backend. Produce and run a valid binary and leave no partial output after failure. | B17a |
| [23](contracts.md#assignment) | P0 | Reassignment breaks declared types and dimensions. A checked integer function returned text. | Checker. Reject invalid writes before execution and preserve the original type across control flow. | B02a, B02c |
| [24](contracts.md#unit-arithmetic) | P0 | Correctly typed quantity addition and subtraction silently become zero natively. | PIR and runtime. Check operators, updates and reductions against independent scalar answers and verify unit erasure. | B02b, B04b |
| [25](ingestion.md#equivalent-json) | P0 | Escapes, missing fields and chunk boundaries change data silently. | Decoder and I/O. Preserve equivalent encodings, reject malformed rows and account for every input across buffers. | B20b, B21b |
| [26](contracts.md#library-surface) | P0 | Six library probes disagree, seventeen fail natively and CSV hides a shared contract failure. | Library and backend. Match every supported signature, result shape and failing control to the catalog. | B06a, B06b |
| [27](ingestion.md#distributed-execution-and-missing-work) | P0 | An absent file or worker can produce a successful empty report. | Runtime and example maintainers. Surface incomplete work, bound retries and recover without duplicates. | B09a, B09b |
| [28](comparisons.md#from-edit-to-executable) | P1 | The unchanged build hides a 90-fold change after an edit. Native compute and regex lag several peers. | Compiler and tools. Profile changed builds and hot loops. Publish matched results with regression budgets from repeatable measurements. | B04a, B05b, B21a |
| [29](runtime-bench.md#configuration-and-execution) | P0 | Incompatible memory contracts pass. Profiles accept rejected settings and display simulated slot counts. | CLI and packages. Resolve owners consistently. Verify physical selection and distinguish estimates from observations. | B07a, B12g |
| [30](runtime-bench.md#pressure-and-reset) | P0 | Slab reload restored correct data but doubled live bytes beyond budget. | Runtime. Reserve room before reload or return a typed error without partial state. | B07d |
| [31](runtime-bench.md#pressure-and-reset) | P1 | Identical tree batches grew from four to 61 retained pages. | Runtime. Show bounded reuse and separate reset, adoption and wiping cost. | B07c, B07e |
| [32](workflow-bench.md#installation-and-identity) | P0 | All local checksums match but the WASM bundle differs from its provenance subject. | Delivery. Verify every final archive against one authenticated candidate record. | B17c |
| [33](workflow-bench.md#package-delivery) | P0 | Failed signing leaves an archive. A changed version payload overwrites an existing local release. | Registry. Stage and verify file contents, reject conflicting writes and preserve the previous version. | B12g, B12h |
| [34](workflow-bench.md#spelling-and-safe-edits) | P0 | A spell fix changes program output from 3 to 4. | Tooling. Reject colliding renames before writing. Verify binding identity across packages. | B11e |
| [35](workflow-bench.md#spelling-and-safe-edits) | P1 | Editor and CLI disagree about project words. Ordinary technical terms generate repeated warnings. | Editor and docs. Share project settings. Score a labeled corpus and protect code and strings. | B11d, B13a |
| [36](workflow-bench.md#test-runner-and-docs) | P0 | Missing E2E selection passes. Invalid tier runs everything. VM output claims both backends. | Testing. Fail invalid or empty required selections and prove the executed matrix. | B10a |
| [37](workflow-bench.md#debugging) | P0 | A breakpoint displays variables from future lines. | Debugger. Verify suspended state and pending effects at each stop in VM and native modes. | B13b |
| [38](effects.md#a-child-test-that-really-catches-an-edit) | P0 | A working E2E child test gets zero coverage and mutants. Mutation succeeds on an already failing test. | Test runner. Align the child result schema, verify a green baseline and propagate actual child coverage and mutant IDs. | B10c, B10f |

## Recommended order

1. Reproduce the P0 findings against a pinned candidate. Preserve failing inputs before changing behavior.
2. Resolve the meaning of constraints, exports, evidence labels and service errors. Then correct the starter and browser journeys.
3. Exercise the complete workflow while delivering tasks 1–5. Measure failures alongside successful runs.
4. Freeze study materials after repairing the broken lessons. Complete task 6 and capture the full baseline during alpha.
5. In beta, repeat the matrix, polish the experience and complete task 7 against the release candidate.

## Evidence boundary

I used the locally packaged compiler after verifying all eight sibling checksums.
Its SHA-256 matched `target/release/prpl`. I used a temporary prefix, copied examples and isolated test data.
This verifies local consistency. It cannot authenticate a public release or establish a clean-machine installation.
The catalog inventory uses the revision above. Concurrent edits appeared during review, including new library entries and examples.
The results apply to the [identified executables](benchmarks.md#sha-256-identities). They do not qualify those later edits.

I inspected the public portal and ran the repository’s browser suite locally.
The linked notes distinguish observed behavior, source inspection and proposed tests.
This review samples the implementation across its main surfaces. It cannot certify every program, platform or dependency.
This review changes no feature, published page, acceptance criterion or task status. It adds no automated gate.
