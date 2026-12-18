# Alpha.5 delivery review

## Starter and native application checks

Bare `prpl init` created `pkg.toml`, `main.prpl`, `greeting.prpl`, `main_test.prpl`, and `.gitignore` in an empty directory.
The application printed `Hello, PRPL!`. Its generated test passed with both memory backends.
The [quickstart gate](../../../../scripts/verify_quickstart.py) generates the guide and replays its commands.
The [package loader regression](../../../../crates/prpl-pkg/tests/pkg_loader_and_manifest.rs) checks test-only symbol visibility.

The candidate compiled a small program before and after adding a test and a proof.
Both native executables were byte-identical at 5,424 bytes. Enabling tree shaking and optimization produced the same bytes.
The test command ran the test. The proof command discharged its obligation.
This comparison covered ordinary native application builds.
A second comparison added a helper called only by a test. Both build modes still produced identical binaries.

The [application regression](../../../../crates/prpl-cli/tests/delivery_e2e.rs) builds with caching disabled.
It compares application bytes before and after adding test and proof blocks in both build modes.

The generated starter exposed an LSP bug. Workspace functions appeared as values in protocol completions.
The language server now uses the correct tags for completion and outline requests.
The desktop extension now forwards declaration kinds. Monaco also displays record types and methods with their correct kinds.

The [starter editor test](../../../../web/starter_editor_test.mjs) uses files from a real initialization.
It requests native completion and selects the function in Chromium. Selection must restore the original caller byte for byte.
The [installer journey](../../../../web/test_install_quickstart.mjs) passes the documented project's files to the same test.
The [desktop journey](../../../../editors/vscode-prpl/tests/extension-host.cjs) opens both starter files and requests the function from VS Code.
Both editor paths passed locally. The pre-push and release scripts include these checks.

The release-built CLI used for the desktop journey has SHA-256 `8568db79afeb265f03bdba0ea372b2192af874aaba3d3925207cabe66a26c47e`.
The site and IDE carry identical WASM bytes. The local site passed drift checks across 340 files.
All 484 Rust tests passed. Nextest reported one open output handle during that run.
The leak-reporting replay passed all 484 tests with zero skips and no reported leaks.
Its receipt is `target/delivery/alpha5-starter-workspace-leaks.log`.
The redacted source scan found zero leaks across 2,065 candidate files.
Strict Clippy passed. Both SMT solvers, ten certificates, Alive2, and three bounded Quint models passed.
The corresponding receipts are `alpha5-starter-workspace.log`, `alpha5-starter-clippy.log`, and `alpha5-starter-formal.log` under `target/delivery`.
The exact alpha.5 release rehearsal still requires a clean revision and passing performance and mutation gates.

Both independent release builds produced identical CLI bytes.
The documented installer and browser journey passed using the local Linux archive.
The installed server passed the typed CSV protocol replay, closing A5-11.
See `alpha5-starter-installer.log` and `alpha5-starter-packaged-protocol.log` under `target/delivery`.
The archive still reports alpha.4. The WASM provenance gate rejected differences between the site and the current commit.
The package verification receipt is `target/delivery/alpha5-starter-package.log`. A5-43 and A5-72 remain open.

The release-built compiler repeated the complete HTTP measurements after the focused mutation campaign finished.
Both runs passed all forty trials, response checks, and thirty-second memory caps.
They averaged 3,655,824 and 5,341,789 replies per second with 860,160 and 966,656 cgroup bytes.
The first depth-one median was 115,622.5 replies per second. The repeat reached 119,654.
The historical comparator stopped at a 36.68% loss against its 12.98% allowance.
The rebuilt server matched the earlier passing and failing binaries byte for byte.
These results keep performance qualification open. The receipts use `target/delivery/alpha5-starter-http-*`.

The A5 register has 36 checked tasks out of 72.

| Area | Checked | Open |
| --- | ---: | ---: |
| Typed CSV, completion, and AST | 14 | 0 |
| Spelling | 5 | 5 |
| Numeric bounds and reusable types | 10 | 0 |
| Incremental native builds and workspaces | 0 | 7 |
| Documentation and website components | 4 | 11 |
| Release gates, performance, and cleanup | 3 | 13 |

The delivery-defect, ownership, and factory registers contain eleven additional unchecked tasks.

## Cache isolation follow-up

A full mutation run exposed a cached foreign-target sanitizer build.
The native compiler accepted that entry before checking whether it supported the requested target.
The compiler now rejects the request before reading the cache or creating an output file.
A regression seeds invalid entries for both sanitizer modes and checks the diagnostic and filesystem.
Three cache tests and five native code generation tests passed, including the original failing case.

The mutation run also wrote into the user's compiler cache.
The confirmed foreign-target fixture now resides in `target/delivery/alpha5-port-mutant-foreign-fixture.bin`.
The runner now disables shared native cache hits and supplies private cache directories.
Cache contract tests enable private caches explicitly. All twenty delivery controls passed.
The previous full campaign was interrupted. Its observations cannot qualify this revision.
The new delivery receipt is `target/delivery/alpha5-port-private-cache-delivery.log`.
The resulting compiler SHA-256 is `25bcc97ca2dc7e24ba697e0bbbaf3a79cdf00f1e2dcc0eace7c85ec217587537`.
The private cache exposed a package test that assumed the default directory.
The fixture now exercises both a package-local cache and a configured directory in separate child processes.
It passed with an unusable inherited cache path and inherited offline mode.
All 479 workspace tests passed with zero skips using a fresh private native cache.
Strict workspace Clippy passed. Both SMT solvers, ten certificates, Alive2 checks, and three bounded Quint models passed.

The delivery chain stopped at the HTTP comparison for this compiler.
The first depth-one median fell 13.44% below the archived value. The repeat fell 29.17%.
The allowance was 12.98%. The Go reference fell 9.12% and 24.21% in the same trials.
The PRPL server executable matched the earlier passing build byte for byte.
Both capped runs met the absolute target for thirty seconds.
They averaged 4,177,415 and 4,625,684 verified replies per second, using 868,352 and 864,256 cgroup bytes.
Both receipts use `http-run.BYdlfo83` in `target/delivery`.
Independent Rust mutation testing started with 3,699 cases in `target/delivery/private-cache-mutants.71haotOo`.
All 479 tests passed on its unmutated copy.
The full campaign then caught the cache namespace mutation that previously survived.
The stopped campaign's temporary 8.4 GB build was removed. Its logs and inventory remain available.

## Embedded and toolchain regressions

The native fallback test runs with an empty tool directory, then adds a host compiler.
It caught the surviving cross-target mutation. Its receipt is `target/delivery/alpha5-port-toolchain-selection.log`.

An embedded compiler test exposed a missed clock call inside a record.
The compiler now walks PIR statements and expressions with the shared visitor.
It checks record fields, spreads, function defaults, and validation predicates.
The nested restrictions and constant recovery passed through the embedded backend.
ARM and RISC-V also passed the full QEMU gate. See `target/delivery/alpha5-starter-embedded.log`.

The symbol audit now has a regression using a real object with one unresolved board routine.
It checks the reported name before and after allowing that routine.
It also requires inspection failure when the object is missing.
The focused native backend campaign caught all nine replacements of the symbol audit.
The receipt is `target/delivery/alpha5-embedded-symbols-exact.log`. The inventory matched the caught list exactly.
An earlier focused command also selected unrelated packages with only the symbol test enabled.
It was stopped and superseded by the explicitly scoped nine-case run.
The temporary 6.8 GB mutation build was removed. Its inventories, results, and logs remain available.
The isolated full run stopped after the compiler changed. Its results include five surviving mutations across three affected checks.
The full mutation gate remains open for the final candidate.
The earlier coverage campaign passed every core floor. See `target/delivery/alpha5-port-private-cache-coverage.log`.

## Native formatting and file length review

The previous preview missed formatting differences in five tracked and two new C files.
Formatting also exposed a 1,013-line runtime file.
Native value constructors now live in `rt_values.c`. The two files contain 770 and 243 lines.
The new gate checks every first-party C and C++ source using the project style.
The commit hook checks index contents. Delivery checks both tracked and new source files.
The existing vendor fingerprint check protects upstream sources.
The gate rejected malformed staged code despite a corrected working file.
The hook accepted the corrected index. All hook E2E cases passed.
Native formatting, ownership, file length, and complexity checks passed.

The formatted compiler SHA-256 is `ae36fdba38c1a2d394b812024d1a825be8e09eee6a9f2fa72320be9df65a09c5`.
All 477 workspace tests passed with zero skips. All 17 WASM tests passed.
Gitleaks scanned 2,060 source files and reported zero findings.
The compiler passed 201 previous example paths and levels, all 167 frozen cases, and both tool performance comparisons.
The working-tree delivery receipt is `target/delivery/alpha5-port-formatted-delivery.log`.

Both HTTP replays passed on the formatted compiler. Each included 40 trials and a 30-second capped run.
The capped runs averaged 4,860,881 and 4,219,803 verified replies per second.
Their peak cgroup memory measurements were 864,256 and 942,080 bytes.
Depth-one throughput fell 7.60% and 5.84% against the reviewed report. The existing limit was 12.98%.
The raw receipts use `http-run.yRlnc4qz` in `target/delivery`.
All twelve WASI binaries matched the VM under Wasmtime.
All twelve browser binaries matched the VM under Chromium.
The target receipt is `target/delivery/alpha5-port-formatted-wasm-targets.log`.

The site-input guard exposed a fixture-order bug in the WASM gate.
The gate now checks fixture presence before it needs the container toolchain.
The missing-fixture control passed. All twelve positive cases passed again on each WASM target.
The formal replay passed both solvers, ten certificates, Alive2 checks, and three bounded Quint models.
Local package signing, filtering, interrupted writes, and concurrent publication also passed in a temporary registry.
Eight OCI cases passed. The sandbox denied a write to a writable container mount.
ARM and RISC-V QEMU agreed with the VM. Python extension and Arrow tests passed.

The delivery preview then stopped during coverage.
A concurrent fork could retain the writable executable descriptor in the native launch fixture.
The isolated test binary preserves the exact retry count and checks both busy and ordinary exit codes.
The isolated case and all seven former sibling cases passed.
Fresh coverage uses `target/delivery/alpha5-port-isolated-native-coverage.log`.
All five core crates passed the 85% line and 80% branch thresholds.
Diagnostics recorded the lowest line coverage at 85.36%. PIR recorded the lowest branch coverage at 83.96%.
The raw LLVM receipt is `target/delivery/coverage.Zu4LZpsw.json`.
The complete Rust inventory contains 3,696 mutants in `target/delivery/port-reviewed-mutants.uJfhYKdj`.
All 477 tests passed on the unmutated copy.
The first surviving change let sanitizer builds reuse old cache entries.
The added compatibility regression checks ordinary builds and each sanitizer against the former cache format.
The focused replay caught that mutation through the new regression.
Its receipt is `target/delivery/alpha5-port-cache-v2-regression.log`. The larger campaign started before this test change.
All seven native runtime stages passed, including four CBMC proofs and an 80% Mull mutation score.
Both optimized LLVM builds matched the VM. The concurrent quick timing sample cannot establish isolated performance.
The 25-step Docker IDE journey passed against the formatted compiler.
VS Code, native LSP, and browser WASM passed typed CSV completion and recovery.
The Web IDE produced all six expected output files from its format example.
The editor receipt is `target/delivery/alpha5-port-formatted-editor.log`.
The portal passed all 48 pages at three widths and two zoom levels.
All ten Chromium journeys passed, including eleven runnable book lessons.

The clean release rehearsal stopped before packaging. The workspace version still reads alpha.4.
The Port fixes are available locally for review. The clean alpha.5 revision still needs selection.

The previous compiler passed a fresh HTTP replay after host load fell.
Its two depth-one losses were 3.23% and 3.82%, within the 12.98% limit.
The two capped runs averaged 5,099,665 and 4,909,595 verified replies per second.
Their peak cgroup memory measurements were 950,272 and 864,256 bytes.
Its benchmark receipts use `http-run.HDSi9W3g` in `target/delivery`.
Editing the running preview script interrupted that pipeline after measurement.
The unchanged report verifier accepted both saved receipts independently.
Qualification restarted from the beginning with the formatted source.

## December 16 compiler verification follow-up

The compiler's SSA representation discarded scalar range checks before storing a typed value.
A regression captured the missing instruction in the rendered program.
Lowering now preserves the bounds, message, source line, and operand metadata.
The regression verifies both scalar and record guards before their first store.
Its failure and recovery receipts are `target/delivery/alpha5-port-ssa-before.log` and `target/delivery/alpha5-port-ssa-after.log`.

The rebuilt compiler has SHA-256 `f14032432480ceb923160ed034d9484f760e746489934aad117d09d96f1a3c63`.
All 477 workspace tests passed with zero skips and zero handle warnings.
All 17 WASM tests passed. The native and browser language servers passed the typed CSV protocol check.
The full source scan checked 2,057 files and found zero secret findings.
Ownership, cyclomatic complexity, and file length scans found zero violations.
Dependency advisories, licenses, bans, and sources passed.
Both SMT solvers, ten Alethe certificates, Alive2 checks, and three bounded Quint models passed.
The latest receipts use the prefix `target/delivery/alpha5-port-review-`.

The complete Rust diff now contains 3,696 mutations.
The earlier compiler averaged 4,983,427 and 5,027,517 verified replies per second during its capped runs.
Both stayed below 869,000 cgroup bytes.
Its first depth-one median missed the archived comparison by 35.95%.
The repeat reached 174,226 replies per second. The first run remains a failed gate.
The raw receipts are `target/delivery/http-run.Urtr2g6O-first.json` and `target/delivery/http-run.Urtr2g6O-repeat.json`.

## December 16 record spread follow-up

A spread once let port zero through a typed binding.
Both engines now validate the surviving field after all overrides.
They accept a valid override even when its discarded predecessor falls outside the range.
A second regression covered recursive records. Both engines now report the full path, including repeated field names.
Shared and recursive declarations use one schema rule per record type.
A regression checks both shared branches and the recursive edge.

| Check | Local result |
| --- | --- |
| Workspace | All 475 tests passed. Three handle warnings cleared on an isolated rerun. The additional schema-sharing test passed separately. |
| Native C11 and VM | All 22 integer-range integration tests passed. Each runtime regression checks both engines. |
| Solver | All 15 solver tests passed. Invalid nested spreads produced counterexamples. Corrected values were proved. |
| Browser VM | The rebuilt WASM passed all 17 tests, including recursive spread failure and recovery. |
| Formal checks | Both solvers verified 16 obligations. Carcara checked ten certificates. Alive2 and all three bounded Quint models passed. |
| Compatibility | The release build checked 201 previous example paths and language levels. Both paired tool workloads passed. |
| Static site | The bundle contains 340 files. The builder found zero broken links. |
| Standards | The repository scan found zero ownership, complexity, or file length violations. Strict workspace Clippy passed. |

Chromium passed the account, typed CSV, and spelling journeys against the rebuilt local site.
The cleanup gate found 76 older LLVM profiles. They now reside in the local delivery evidence directory.
The coverage runner now isolates its binaries and intermediate objects.
A failing Cargo fixture verified cleanup and protected both shared Cargo paths.
All 20 delivery controls passed. The full diff contains 3,693 Rust mutations.

The release compiler SHA-256 is `6ab0faf9064f5b76a35bb2e1e97cbef66ade4c18db68bdff5118e5a898e95ac9`.
The focused, WASM, and workspace receipts use the prefix `target/delivery/alpha5-port-graph-`.
The earlier depth-one HTTP comparison lost 24.62%. The allowed loss was 12.98%.
The full Rust mutation run and clean release rehearsal remain open.

## Earlier sanitizer candidate

The Port regressions pass on native C11 and the VM.
The full working-tree scans found zero ownership, complexity, or file length violations.
The pinned upstream LibYAML exception remains in the source inventory.
That compiler SHA-256 was `7455eb115a8bfa07cf70af558dedaa4230e7d621acc1c0bc86515d8102bcb1f2`.

| Check | Observed result |
| --- | --- |
| Workspace | All 472 tests passed. The upper-bound regression also passed with a native worker function. |
| Sanitizers | Native builds link the requested GCC sanitizer runtimes. Release tests verify their instrumentation before execution. |
| Negative control | The hook suite rejected two uninstrumented executables before execution. All 19 delivery tests passed. |
| Native runtime | All seven stages passed. Mull caught 80%. Four runtime CBMC harnesses passed. |
| HTTP handler | ASan, UBSan, both CBMC harnesses, and arithmetic checks passed. |
| Cluster transport | The instrumented binary returned `CLUSTER_C11_OK`. |
| Compiler cache | Five isolated environment cases passed. The regression caught both cache-location mutations. |
| Formatting | Cargo formatting and strict workspace Clippy passed. |

The old Zig build accepted sanitizer flags but omitted instrumentation.
An unrelated timing assertion produced a false mutation result.
The full Rust campaign stopped after that discovery. Its partial score cannot qualify the release.
Fresh tests also exposed invalid loop state across native fault unwinding.
The repaired compiler preserves that state and handles capped ranges near the signed integer limit.
Cross-target sanitizer builds now report that they require the native host target.
Sanitized artifacts use a new cache namespace.

The workspace receipt is `target/delivery/alpha5-port-instrumented-workspace.log`.
The native runtime receipt is `target/delivery/alpha5-port-instrumented-runtime.log`.
The cache mutation receipt is `target/delivery/alpha5-port-cache-focused.log`.
The local delivery transcript is `target/delivery/alpha5-port-instrumented-delivery.log`.
The full Rust mutation result and clean alpha.5 release rehearsal remain open.

## December 16 Port fixes

This local review covers the working tree based on `06d3174`.

| Path | Acceptance evidence |
| --- | --- |
| A5-31 | The native compiler and VM accepted computed nested ports 1 and 65535. |
| A5-31 | At 0 and 65536, both reported F005 at line five with `listener.port: choose a port`. |
| A5-31 | The checker and both run commands rejected invalid literals and Boolean fields with E005 at line four. |
| A5-32 | A real consumer imported an alias chain despite declaring its own incompatible `Port`. |
| A5-32 | Both engines accepted the endpoints and rejected adjacent values with the schema's message at line four. |

The delivery script runs `crates/prpl-cli/tests/integer_ranges.rs` against its candidate executable.
Source and package checks run before execution.
The package-level repair passed all 467 workspace tests with zero skips, including optimizer, solver, sandbox, and CLI regressions.
All 167 frozen cases passed. The runner compared 127 native and VM outcomes.
The optimizer test checked native scalar output and overflow with optimization enabled and disabled.

The first native dispatcher refactor increased the optimized streams executable from 80,720 to 84,672 bytes.
Direct calls reduced it to 64,848 bytes. Specializing list and text methods reduced it again to 64,496 bytes.
All four builds returned the same three stream values.

The file size scan reported zero violations.
Native fragments retain the filesystem, regular expression, system, and RPC implementations.
The native emitter separates loop emission and unboxed tests.
The site separates benchmark charts, editor commands, telemetry, and Monaco integration.
Chromium passed all ten portal and browser IDE journeys.
The supplier exception pins the complete local LibYAML 0.2.5 distribution.
Comparison against the upstream archive found only trailing whitespace differences in three files.
Both engines parsed quoted YAML and nested records. Both rejected malformed tokens.
Changing or deleting the pinned scanner failed the supplier check. Restoring it passed.

The formal suite passed 16 SMT cases, ten Carcara certificates, eleven Alive2 refinements, and three bounded Quint specifications.
CBMC checked the native integer predicate and rejected both strict-endpoint mutations.
These proofs cover their named properties. The full working-tree scan now passes its complexity, file size, and ownership checks.
Tree shaking now retains dependencies referenced only by table-driven tests. The expansion suite passed all eight tests.
The [complexity inventory](complexity.md) records the final source counts.
Local transcripts use `target/delivery/alpha5-port-*`. Release qualification remains open.

The solver previously proved that two cubed equals six. The integer proof now checks the true result and intermediate overflow.
Unsupported floating powers return an unverified outcome. Both engines handle the largest positive signed integer exponent.
Both engines report the same source line for jagged matrices. Runtime shape mismatches use F009 under S-TYP-35.
Both engines enforce dynamic memory budgets during list allocation. Tests cover invalid units and overflowing sizes.
The generated Linux sandbox and standalone runtime now share their policy. Read-only mode requires Landlock ABI three or later.

The source scanner found a private key marker in the audit command's detector table.
The compiler, CLI, and WASM editor now share one credential detector.
Tests check private headers, public headers, exact-length service keys, short keys, and embedded word boundaries.
Gitleaks scanned the candidate source files and 105 historical commits. Both scans reported zero findings.
The OCI gate passed eight container conformance cases. Read-only mode denied writes inside a writable temporary mount.
The latest browser bundle passed all 15 WASM tests. Its 340 site files passed link checks.
Strict workspace Clippy passed. Mull scored 81%. The original Zig sanitizer build lacked instrumentation.
The original sanitizer and interrupted Rust mutation results cannot qualify this candidate.
The SMT suite passed 16 obligations and ten certificates. Alive2 passed eleven refinements. Quint verified three bounded models.
The working-tree delivery preview and clean revision rehearsal have separate receipts.
A5-72 requires a clean revision. This review includes uncommitted changes.

The alpha.4 comparison exposed one regression in the payments workspace.
The entry module's Level 3 mutation rule incorrectly governed a Level 2 dependency.
The checker now applies each source package's declaration rules before checking the linked program.
The CLI checks dependency errors at their original paths and lines. The linked taint and memory checks still run.
The local comparison passed all 201 example paths and levels against the pinned alpha.4 archive.
A regression runs check, build, native execution, and VM execution across three dependency levels.
Candidate CLI tests reject an oversized entry file and an oversized sibling separately.
Both engines accept both files at the configured limit.
The paired alpha.4 comparison passed all 201 example and level combinations.
Median execution time fell 0.55% for grep and 9.18% for jq in ten paired trials.
The compiler SHA-256 was `4b55b6f8e739bb7bc151da8d68bd6ce16356365b8efdbf53eaa962e9eeff17a3`.

The HTTP route proof exposed a second solver issue.
A concrete text field prevented verification of its neighboring integer payload.
The solver now preserves literal text in records. Regression tests accept the correct payload and refute a substituted value.
The old solver also proved `port(0) == 0`. Both execution engines reject that call.
Proofs now check reachable range conversions, including nested fields and short-circuit conditions.
All fourteen solver tests passed after these repairs.

The three-package optimization fixture now declares Level 2 for both libraries that export functions.
The consumer runs at Level 1. Its four optimization and tree-shaking combinations passed.
Regressions cover invalid dependency levels, valid TOML comments, and recovery after correcting the manifest.

The corrected compiler passed 469 workspace tests and all 16 STRIDE cases.
Its SHA-256 was `8eff20f084f398eaf0cd9810fbcc3835da41c014c78be4857e740f7ce0590dd9`.
All 201 previous example and level combinations passed.
Grep took 0.67% longer and jq took 8.41% less time. Both met the 5% regression limit.
All three HTTP example proofs passed. The deliberately broken examples produced counterexamples.
The benchmark now removes its load client before the server. They share a network namespace.
A live Podman regression checked cleanup, repeated cleanup, and survival of an unrelated container.

Fresh coverage passed in all five core crates. Every crate exceeded 85% line coverage and 80% branch coverage.
The browser mutation gate passed at 86.94%. The installed VS Code extension passed its completion and spelling tests.
The isolated IDE passed 25 browser checks. Both native and WASM language servers passed the typed CSV protocol replay.
The portal passed 48 pages at two zoom levels and three viewport widths. All ten Chromium journeys passed.
Fresh coverage counters are in `target/delivery/coverage.MoABSpMZ.json`.
The Rust mutation campaign selected 3,635 changes. Its disposable copy keeps candidate sources available during testing.

Both thirty-second HTTP runs met the absolute throughput and memory targets.
The first sustained 4,812,809 requests per second with 872,448 peak cgroup bytes.
The repeat sustained 4,119,527 requests per second with 921,600 peak cgroup bytes.
At depth one, the repeat fell 28.09% below the historical median. The limit was 12.98%.
The unchanged Go reference also slowed from 90,386 to 67,720 requests per second between runs.
The performance gate remains open. Receipts are `target/delivery/http-run.UzM8j9Fq-{first,repeat}.json`.
Ten further pairs alternated the candidate and the archived alpha.3 server on this machine.
The rebuilt alpha.3 server matched the recorded SHA-256. Both servers ran the same load client.
Each server won five pairs. The median paired change was −0.36%, with individual changes from −31.59% to +125.18%.
This diagnostic comparison used depth one. Its raw samples are in `target/delivery/alpha5-port-http-paired.json`.

The release rehearsal stopped at its clean checkout check.
The working tree still carries alpha.4 metadata. Alpha.5 release qualification remains open.

### Additional regression checks

The earlier native C run reported an 81% Mull score. Subsequent inspection invalidated its sanitizer result.
Both HTTP proof harnesses passed CBMC. The HTTP checks also passed Z3, cvc5, and sanitizer tests.
The browser mutation score reached 86.94%. The website replay covered 48 pages and ten browser journeys.
All five measured core crates exceeded their line and branch coverage thresholds on the intermediate build.
The native grep example matched ripgrep in all 64 comparison cases.
These include read boundaries, unterminated lines, grouped repetitions, and word boundaries.
The containerized IDE passed 25 browser checks, its sandbox checks, and the typed CSV replay.

The PIR reader previously skipped bounds after column 32. The new regression checks missing, blank, and out-of-range values there.
The unboxed emitter now checks signed arithmetic and resolves negative list indices before reading.
The workspace suite exercises both engines and both native optimization settings.

Two independent 30-second capped runs reached 4,952,861 and 5,043,621 requests per second.
Each used 868,352 cgroup bytes and passed the wire checks.
The first depth-one median fell 15.63% below the reviewed measurement. Its allowance was 12.98%.
The comparison gate failed. The reference also slowed during that run. The cause remains unconfirmed.
Both later depth-one measurements cleared the historical threshold. Their paired receipt failed source verification after Cargo.lock changed.
The recorder now checks compiler, source, and executable digests before accepting measurements.
Changing a build input or measured binary prevented a new receipt. Stable inputs produced a receipt.
The next pair reached 5,044,480 and 4,420,598 requests per second. Memory peaked at 937,984 and 868,352 bytes, respectively.
Both passed their historical comparisons. Throughput fell 13.29% between runs at depth 32, exceeding the 5% allowance.
The full pair therefore failed. Its cause remains unconfirmed.
Keep all raw receipts and failed comparisons under `target/delivery/alpha5-port-http-*`.

## Earlier range and spelling candidate

### Range checks and spelling data

The CLI regressions check 0, 1, 65535, and 65536 through the native compiler and VM.
A5-28 checks mutable writes, compound arithmetic, shadowing, and recovery at both endpoints.
Invalid integer slash division now reports E009 through an alias.
A5-29 checks named parameters before the body runs. Runtime faults identify the parameter declaration.
A5-30 checks ordinary integer returns and reports the executed return line.
Passing a named function as a value preserves its checks.
A5-33 reads an actual JSON file. Both engines preserve the field path and the declared error message.
The type-driven fuzzer now generates arguments within their declared integer ranges.
Chapter two generates its examples from a passing test with a bounded parameter, return, and reassignment.

SIZE-09 moved 2,501 vocabulary entries and 383 spelling pairs into the spell crate's data directory.
An entry-by-entry comparison against the committed dictionary preserved ordering, duplicates, and multiword replacements.
The crate tests load every entry through the offline checker.

### Runtime, documentation, and ownership

SIZE-10 separated VM codecs, queue and board state, tests, and host calls.
SIZE-11 separated Markdown rendering, page layout, styles, and site assembly.
The site builder shrank from 2,219 lines to 730. All 332 generated files matched a fresh build.
The HTTP recorder now verifies its historical input against the pinned alpha.3 revision.
Chromium replayed the chart at three widths. Both poster orientations rendered from the shared stylesheet.

The VM, PIR validator, and native record emitter now use shared validation messages.
The C typed-file reader takes its messages from the diagnostic catalog.
VM faults use catalog codes. Dynamic HTTP, memory, stage, and file errors use diagnostic factories.
FAC-19 through FAC-22 cover misplaced messages and codes. Each ownership fixture rejects the violation and accepts its repair.
The full ownership scan reported zero findings.

FAC-16 and FAC-17 cover the root README and its generated first-project guide.
Two documentation tests produced those files and the developer reference in one run.
An empty suite and a failing assertion each preserved the previous outputs.
Changing the expected result and editing the guide triggered drift for both outputs. Regeneration repaired both.
FAC-18 now catches extra stdout after the expected greeting. Restoring the starter makes the replay pass.
The candidate ran the README and developer reference commands in separate empty directories.

### Verification and remaining defects

The verified debug executable has SHA-256 `bf306f5c152f23907c7bbae07a7ade7d23414970fbe27d9be07e3bb11c325578`.
The local review copy is `target/delivery/prpl-alpha5-range-review`.
All 445 workspace tests passed with zero skips. Rust formatting, strict Clippy, and typed-file C formatting passed.
All 167 frozen cases passed, including 127 VM and C11 comparisons.
Both engines passed six typed-file round trips, external documents, and malformed input tests.
Native and WASM language servers passed the CSV protocol replay.
Chromium checked field completion, hover, spelling correction, AST spans, undo, and error recovery.
The language book generated 21 files from 15 tests. Seven documentation gate tests passed.
The 16 STRIDE regression tests passed. Gitleaks scanned 105 commits, tracked changes, and 64 untracked paths.
CBMC proved signed 64-bit range membership with optional endpoints. It rejected both endpoint mutations.
The SMT suite verified 16 cases. Carcara checked ten proof certificates.
Alive2 passed eleven refinements and two negative controls. Quint passed bounded verification for three specifications.
The HTTP route passed its wire tests, proof witnesses, mutation checks, and entrypoint control.
The coverage receipt is `target/delivery/coverage.RNGvvc66.json`.

| Core crate | Line coverage | Branch coverage |
| --- | ---: | ---: |
| Syntax | 93.02% | 83.83% |
| Checker | 94.07% | 84.75% |
| PIR | 95.41% | 83.13% |
| Diagnostics | 85.20% | 100.00% |
| Configuration | 98.72% | 93.18% |

This earlier delivery run stopped at 213 complexity findings and ten oversized files.
The previous local review counted 225 complexity findings and thirteen oversized files.
Tree shaking now retains dependencies referenced only by table-driven tests. The expansion suite passed all eight tests.
The [complexity inventory](complexity.md) identifies every remaining function and file.

At this checkpoint, A5-31 rejected a computed `listener.port` inside a typed record literal.
At this checkpoint, A5-32 rejected a computed value bound to an imported `schema.Port`.
Both engines returned E005 for 0, 1, 65535, and 65536 on both paths.
Both paths must accept 1 and 65535. Invalid fields must identify their path.
The full mutation campaign, release packaging, performance qualification, and publication remain pending.

## Earlier December 16 candidate

The local candidate starts from `06d3174` and includes uncommitted changes.
The debug CLI SHA-256 is `b9be1e293bcb9cf5564daa87587912e688ea2cbc415710a8607aeea0bedcf1a0`.

| Task | Reproduced defect | Verification |
| --- | --- | --- |
| GD-17 | Explicit package limits disappeared when their values matched Level 2 defaults. | The candidate checked six numeric limits at Levels 1 and 3. |
| A5-27 | The checker rejected computed integers assigned through a bounded type alias. | Native and VM tests checked both endpoints, both adjacent values, custom text, and the fault line. |
| GD-08 | The published syntax reference contained hand-written examples. | Nine passing recipes now generate the reference. Each published recipe also passed its native test. |
| GD-15 | The implementation file limit had no delivery check. | Index and worktree fixtures passed at 1,000 lines. The extra line blocked the staged file. |

The CLI now checks source length before execution or compilation. Relaxing the limit restores both operations.
The resolver retains workspace ceilings when resolving member settings.
The integer tests also cover a negated function result and exact signed bounds beyond floating-point precision.
The release script passes the candidate binary to these tests through its delivery verifier.

Removing a required syntax example stopped generation even after removing its curriculum entry.
Restoring the lesson reproduced the reference byte for byte. The staged check caught an altered output hidden by a working-tree correction.
Fifteen book tests generated twenty-one files. The README and developer reference passed their separate quickstart replay.

All 435 workspace tests passed with zero skips. Native builds required write access to Zig's cache.
Rust formatting and strict Clippy passed. Both typed CSV and Account editor journeys passed in Chromium.
Native and WASM language servers passed the CSV completion, hover, edit, and diagnostic recovery checks.
The standards skill passed validation. Its ownership scan reported zero findings.
All 167 frozen cases passed, including 127 VM and C11 comparisons.
The HTTP route passed its wire tests, proof witnesses, mutation checks, and entrypoint control.
The Account proofs and all six typed file formats passed on the local candidate.
The standalone SMT, IR refinement, and Quint suites passed.
CBMC proved the native signed range predicate and found counterexamples for both changed endpoints.
Gitleaks found no secrets in 105 commits, the tracked diff, or 55 nonignored untracked paths.

The first coverage run measured diagnostic line coverage at 84.88%. The minimum is 85%.
The coverage script now includes candidate CLI and documentation recovery tests.
The local coverage receipt is `target/delivery/coverage.ct7JYs2W.json`.

| Core crate | Line coverage | Branch coverage |
| --- | ---: | ---: |
| Syntax | 92.92% | 83.79% |
| Checker | 94.04% | 84.41% |
| PIR | 95.27% | 83.23% |
| Diagnostics | 85.45% | 100.00% |
| Configuration | 98.72% | 93.18% |

The release chain still stops at 225 complexity findings. The previous scan listed 227.
Two verification functions now meet the existing limit. The [inventory](complexity.md) records the final source counts.
The source checker also reports thirteen oversized files, including four upstream libyaml files.
The compiler build driver shrank from 1,098 lines to 970 after moving GPU output into its own module.
All three shader formats passed the failed-write and recovery check. Each successful command reported the actual file size.
Fifty-eight existing alpha.5 tasks remain. Thirteen additional tasks track the individual oversized files.
Computed reassignment, arguments, and returns still need their own range guards and regression tests.
The complete mutation campaign, release packaging, and publication remain pending.

## December 15 baseline

Reviewed on December 15, 2026. Local HEAD was `06d3174`. The workspace included uncommitted changes.
The CLI reported `1.0.0-alpha.4`. The register marks 28 of 72 numbered alpha.5 tasks complete.
Ownership and factory tasks have separate registers. Alpha.5 qualification remains open.

## Verified repairs on the local candidate

The original review listed defects without separate acceptance tasks. Linking that review overstated delivery coverage.
The active register now contains seventeen guardrail tasks. Ten passed their local checks.
The debug CLI reported the alpha.4 version. Its SHA-256 was `1e71e5aa691d57737200985b23d334408ef4dc172ef5f6bb327c84938b6b8585`.

| Tasks | Verified result | Local check |
| --- | --- | --- |
| GD-01 and GD-02 | The checker, JSON, and generated guide agree on all four Level 2 limits. | `tests/hooks/test_candidate_cli.py` exercised each limit, its successor, and recovery. |
| GD-03 and GD-04 | Both depth argument orders work. The Account example keeps its union keys and parsed structure. | The candidate rejected invalid depths and reproduced the same AST after two formatting runs. |
| GD-05 | The candidate accepted every example under examples/. The staged check rejected a bad example after the working copy was corrected. | `scripts/verify_examples.sh` also exercised native execution, VM execution, target builds, and proof examples. |
| GD-06 and GD-07 | Help, shell completions, and the installed manual list config and diag. | The candidate ran both commands. Its manual matched the installed file byte for byte. |
| GD-09 | Passing documentation tests generate the LLM reference from the CLI catalog and tested starter. | Both quickstarts ran in fresh directories. The staged check rejected stale commands and passed after restoration. |
| GD-13 | The site contains 75 formatted PRPL files across 20 IDE projects. | `tests/hooks/test_ide_examples.py` detected a stale Account source and passed after regeneration. |
| GD-14 | Browser package exceptions now name the supplier, version, exact scope, digest, reason, and replacement test. | Hook tests rejected changed bytes and accepted restored bytes. Gitleaks still scanned the bundles. |

The old complexity policy skipped every file under web/vendor/.
The new policy covers only the recorded distributions of Marked, Mermaid, and Monaco.
The portal tests check Markdown rendering, diagram output, and browser content restrictions.
The editor tests check completion and type information using the packaged Monaco editor.
Changes to a pinned distribution need a fresh review. Unlisted vendor files get the usual source checks.

The C backend embeds libyaml 0.2.5. Its eighteen complexity findings still count.
Its upstream archive digest identifies the source. It gives no evidence about PRPL parser behavior.
An exception would need an exact scope, an integration rationale, and replacement tests covering that scope.
The existing six-format tests passed on the VM and native backends.

The release check stopped at 227 complexity findings. The earlier scan found 228.
Sharing the VM and native comparison removed one finding in the example verification script.
The complete coverage, mutation, proof, and packaging gates remain open for this candidate.
The syntax reference, distributed programming skills, broader editor scenarios, and full CLI option coverage still have open tasks.
File size policy and explicit package limit overrides also have open tasks.

### Verification results

| Local check | Result |
| --- | --- |
| Strict OpenSpec validation | Seven items passed. |
| Workspace Rust tests | All 431 tests passed. Nextest skipped zero tests. |
| Rust formatting and strict Clippy | Both passed across the workspace. |
| CLI regression suite | All seven tests passed, including bad inputs and staged file recovery. |
| Generated book regression suite | Four tests passed. Fifteen passing lessons generated twenty book outputs. |
| IDE project suite | Both tests passed. The published sources matched the generated bundle. |
| Chromium portal and IDE | Ten journeys passed with zero console or page errors. |
| Typed CSV editor | Completion, hover types, diagnostics, and AST updates passed after edits and undo. |
| Account editor | WASM rejected invalid composition and narrowing. The restored example passed. |
| Local hook suite | Secret scanning, source ownership, complexity, archived rules, and recovery checks passed. |
| Full local delivery | Ownership reported zero findings. Complexity stopped the chain with exit status one. |

Tests below the blocking check ran separately. The packaged alpha.5 release remains unverified.

## Initial findings before repairs

### Complexity and configuration

Commit `17a0964` set Rust cognitive complexity at 15. Clippy uses that threshold.
Cognitive complexity measures how difficult control flow is to follow.
The new source checker counts decision paths across implementation languages. Its author chose 15 for this separate check.
The user requested complexity checks. The user did not specify this number.

The frozen language specification defines different limits for PRPL programs.
The table compares Level 2 defaults for a package without compliance overrides.

| Source | Function lines | Branch complexity | Nesting | Escape hatches |
| --- | ---: | ---: | ---: | ---: |
| Frozen language specification, S-CMP-2 | 60 | 12 | 4 | 10 |
| Package defaults used by the checker | 80 | 15 | 4 | 5 |
| Values printed by `prpl config --json` | 60 | 10 | 3 | 3 |

The CLI accepted Level 2 functions with complexity 13 and 15. It rejected 16 with E017.
The probe used a fresh package and a separate return branch for each decision.
The frozen specification sets Level 1 complexity off and Level 3 complexity at 10.
The package also defines 1,000 lines per PRPL source file and seven parameters per function.
The repository lacks an equivalent file length check for its implementation languages.

### Other quality rules

| Area | Project requirement | Evidence on this workspace |
| --- | --- | --- |
| Rust | Format code. Deny warnings. Limit functions to 80 lines. | Formatting and strict workspace Clippy passed. Clippy also sets seven arguments. |
| Coverage | Each core crate needs 85% line coverage and 80% branch coverage. | Current candidate qualification remains open. |
| Mutation testing | Rust, native C, and browser code each need 80%. | The current workspace lacks a complete passing campaign. |
| Test tiers | Each delivered subsystem needs unit, integration, and end-to-end tests. | The workspace passed 431 Rust tests with zero skips. |
| Security and proof | Check native memory primitives with CBMC, sanitizers, and Mull. | Earlier proof results cover specific properties. Full candidate verification remains open. |
| Documentation | Use plain English. Limit sentences to 20 words and paragraphs to six sentences. | Markdown checks skip headings and tables. HTML prose checks inspect paragraphs on two pages. |
| Implementation ownership | Keep shared settings, diagnostics, and fixtures with their owners. | The configured source rules reported zero findings. |
| Implementation complexity | The new checker limits each function to 15. | The full scan reported 228 violations, including 18 in vendored libyaml. |

### Features and delivery evidence

| Surface | Verified locally | Remaining work |
| --- | --- | --- |
| Typed CSV and autocomplete | Native and WASM protocol tests passed for field completion, hover, renaming, diagnostics, and recovery. | Replay the packaged native server under A5-11. |
| AST | Chromium verified binding spans after paste and undo. | Extend coverage beyond the typed CSV case. |
| Spelling | Chromium selected the reported typo and cleared its warning after correction. | Complete dictionary reloads, collision handling, and shipped vocabulary. |
| Numeric bounds | Local commits fix signed integer precision and add a range proof. | A5-27 through A5-33 cover seven remaining entry paths. |
| Native workspace builds | The change lists lockfile, caching, invalidation, recovery, parity, and timing requirements. | A5-35 through A5-41 remain open. |
| Executable books | Fifteen tests generated twenty files. Removing any required lesson blocked generation. | Link each broader compiler guarantee to independent evidence. |
| Browser lessons | Chromium exercised both entry points for all eleven chapters and compared their output. | The separate typed CSV authoring lesson still needs its invalid-field example. |
| Syntax and LLM references | The IDE bundle reads both documents. The local CLI ran `prpl sig examples/account_types`. | Generate both references and replay their documented commands. |
| CLI options | Live help omits `config` and `diag`. Both commands exist. | Check dispatch, help, completions, manuals, and actual argument handling together. |
| Formatting | The bundled formatter rejected 21 example files. The Account, HTTP, grep, and jq examples failed. | Repair examples and protect formatting across the CLI, site, and IDE. |
| Skills | The repository mandates the standards skill. It now includes executable book checks. | Verify each distributed programming skill and its examples against the candidate. |
| Release | Local HEAD contains nine commits beyond the locally tracked alpha.4 revision. | Complete coverage, mutation, proof, compatibility, packaging, and release recovery checks. |

The formatter also misread an option value as a path.
`prpl fmt --check --max-depth 2 examples` exited 3 and reported no source files at `2`.
The book previously accepted zero lessons and wrote two files.
The CSV chapter previously lost its test tier and failed with E043.
Both documentation failures now have negative controls and recovery checks.

## Source records

The local review branch is `review/alpha5`. Archive verification passed at `9cbc94c` with the alpha.4 version metadata.
The installed compiler built and ran the Docker examples. The archive contained the committed WASM bytes.
Commit `4d83f18` added eight missing browser examples and a staged site check.
The staged check rejected the missing pages even when the working tree contained the repair.

A5-35 passed on the payments workspace with native build, native run, and VM run.
The fixture kept its root lock unchanged. Restoring a missing lock restored the successful run.

The rehearsal at `ddbde71` passed 484 workspace tests, compiler proofs, C runtime checks, and Python integration.
The fuzz gate then tried to resolve uncached registry metadata. The separate fuzz workspace now has a committed-input lockfile.
The repaired gate passed 34,973 parser iterations and compared 41 programs with the reference VM.

The new CSV lesson found a compiler bug. Native exits lost expressions inside their messages.
Both engines now report `[0].count: expected int`. The VM also returns zero for a bare exit under S-CTL-10.
The [lesson generator](../../../../scripts/verify_lessons.py) runs the starter, valid input, invalid input, and recovery on both engines.
Changing the input station changed both generated files. Restoring the fixture reproduced the published files.
The [browser test](../../../../web/test_lessons.mjs) exercised both lessons using the keyboard at 320, 390, and 1440 pixels.
Each width passed the ready, error, and recovery checks with reduced motion and the published security policy.

- [Frozen language rules](../../../../prototype/PRPL-Draft-6-E2E-v7/PRPL/SPEC.md)
- [Compiler and frontend requirements](../specs/compiler-frontend-and-pir/spec.md)
- [Alpha.5 tasks](../tasks.md#alpha5-task-register-for-review)
- [Coding guide](../../../../docs/guidelines/CODING_GUIDELINES.md)
- [Package defaults](../../../../crates/prpl-config/src/manifest.rs)
- [Printed defaults](../../../../crates/prpl-config/src/lib.rs)
- [Complexity findings](complexity.md)


## Spelling and generated reference

The [fixture inventory](spelling-baseline.csv) records sixteen spelling and configuration checks, plus five editor and fix checks.
The [executable comparison](../../../../scripts/spelling_inventory.py) passed all 21 cases with the updated CLI.
Eight failed on the pinned alpha.4 Linux archive.
The [package guide](../../../../docs/guides/package-spelling.md) comes from an actual CLI correction and editor warning.
Native and WASM editors reported matching ranges for configured words, exclusions, and inline suppression.
The browser kept the document open while its dictionary changed.
The candidate printed zero warnings across 48 documentation files and 77 example files.
Both checks run during delivery.
Local and nested collisions preserve source text. Cross-module identity still needs verification.

## Candidate verification in progress

The [checker regressions](../../../../crates/prpl-check/tests/typed_csv.rs) passed all six cases.
Missing fields, aliases, and scalar assignments carry parser-owned byte ranges.
Native and WASM servers selected both missing field names after an emoji.

Fifteen lesson tests regenerated 21 files. The IDE knowledge base now preserves headings, tables, and code fences.
The rebuilt site contains 352 files with zero broken links. The documentation gate passed across 48 Markdown files.

The [release retry tests](../../../../tests/hooks/test_release_resume.py) passed against a disposable Git remote and an isolated asset store.
They checked lightweight and annotated tags, a conflicting commit, partial uploads, repeat delivery, and conflicting asset bytes.
Two concurrent preparations retained separate compiler builds. A failed preparation preserved the other run and an unrelated file.

Archive qualification and the full release rehearsal remain open.

The [delivery journeys](../../../../scripts/verify_journeys.py) passed locally on the integrated development build.
The CLI, native server, desktop editor, browser, container, and generated lessons each produced their required result.
The container passed all 25 browser steps. Missing results and failed processes stopped the gate in its regression tests.

## Local alpha.5 review on December 16

Release remains on hold. The user authorized local commits and review only.

The rehearsal at `1bdcf36` passed 492 workspace tests, 20 packaged security cases, and all ten Chrome journeys.
Both independent builds produced the same compiler digest. Eight checksums and four provenance subjects matched.
Five core crates passed their separate line and branch coverage thresholds.
The C runtime mutation score was 80%. Browser mutation testing scored 86.30%.

The packaged compiler took 85.96 ms for the median single edit.
The two capped HTTP trials used 32 outstanding requests per connection for 30 seconds.
They sustained 5.52 and 5.46 million requests per second.
Container memory peaked at 966,656 and 962,560 bytes respectively.
These results describe this machine and the specified workload.

The full Rust mutation run stopped after 52 of 4,103 cases.
It caught 33 changes, missed 16, and rejected three during compilation.
The [backend regression tests](../../../../crates/prpl-backend/tests/toolchain.rs) at `b845db4` cover compiler selection.
The focused rerun caught 13 changes. Two failed to compile.
The cache rerun caught all 11 changes. The output directory rerun caught one change and rejected one during compilation.

The supervisor recorded interruption correctly. The inner distribution report incorrectly recorded success for the interrupted stage.
The [interruption test](../../../../tests/hooks/test_release_stages.py) now checks the inner exit status.
The old inner receipt cannot qualify a release.

Local evidence remains under `target/delivery`.
See `release-evidence.jah0kapo`, `run.hrO1hNyR-rust`, `compiler-path-only`, `cache-recheck`, and `cache-path`.
The [page inventory](../../../../tooling/standards/reviewed_pages.csv) covers 51 pages.
Repeat the full rehearsal on one clean revision before accepting A5-72 or A5-78.
Compare two successful local runs with `scripts/compare_release_stages.py` for A5-63.

## Production review and native quantity regression

The rehearsal at `06e6f72` passed 497 workspace tests and the bounded formal checks.
The [unit-valid probe](probes.csv) then exposed a native error outside those checks.
The VM returned `1.0 m`. Native code printed `4.6071824188000174e+18`.
The supervisor stopped the obsolete build. Both reports recorded exit 143. Cleanup reported no errors.
See `target/delivery/release-evidence.7v900xok` and `target/delivery/production-probes-06e6f72.json`.

The scalar bridge interpreted a quantity as an integer and discarded its dimension.
The compiler now marks signatures with physical units and preserves tagged values across those calls.
The [regression](../../../../crates/prpl-cli/tests/delivery_e2e.rs) failed before the fix.
It passed afterwards on the VM and on ordinary and optimized native builds.
The [signature test](../../../../crates/prpl-pir/tests/quantity_signatures.rs) covers input and output dimensions independently.
The backend test checks that ordinary floats still qualify for scalar specialization.

These results cover part of task 1.4. They do not qualify production use.
The existing `csv-shape` probe still reports zero rows on the VM and eight on native.
Both returned `null` for the quoted name. Task 1.12 covers this untyped API.
Keep this separate from the typed CSV file journey.

Before production use, define supported targets and a compatibility policy for programs, packages, and stored data.
Replay the [acceptance suite](acceptance-suite.md) on one candidate and reconcile every engine difference.
Test memory exhaustion, cancellation, recovery after crashes, and repeated delivery under sustained workloads.
Verify signed artifacts, upgrades, and rollback on each supported platform.
Document security support periods, patch procedures, and known limitations.
Check the full [task register](../tasks.md), including the separate documentation and ownership findings.

## Compiler-owned test migration

The draft tree contained 639 tracked files. The old VM fuzz comparison executed Python.
The [new differential test](../../../../crates/prpl-cli/tests/prpl_smith_differential.rs) compared 25 generated programs with native C11.
The parser and formatter processed 200 generated inputs.
The [inventory](../../../../tests/language/conformance/inventory.csv) retains all 130 standalone cases and 37 package cases.
All 167 passed. The runner compared 127 VM and native executions.
The [reference](../../../../docs/guides/conformance-cases.md) links to the maintained fixtures.
The compiler reads expected output from source comments. Only execution files use temporary storage.

The first workspace check caught a stale count of 58 runnable cases.
The enum case now runs successfully. Its negative control uses a generic declaration.
The runtime inventory contains 59 cases. C11 and Cranelift check their source paths against the inventory.
All 500 workspace tests passed with native caching disabled. See `target/delivery/compiler-migration-2.log`.
Both backend suites passed again after sharing inventory handling in the test support crate.

The [cache test](../../../../scripts/verify_native_units.py) populated a cache and forced recompilation.
All objects recompiled. The cached bytes and modification times stayed unchanged.
The [input tests](../../../../tests/security/test_conformance_inputs.py) rejected a changed compiler, cache writes, and altered inventories.
All four passed, including recovery and the draft dependency check. All 20 STRIDE cases passed with the debug CLI.
This does not qualify the release archive.

The old traceability summary ignored 30 rules without direct requirement links.
The live check resolved 262 rules against 134 requirement identifiers after those links were added.
The grammar check passed 29 code blocks and 20 rejection tests.
The site build generated 353 files with no broken links.

### Temporary files and executable tests

The migration exposed 25 source files containing fixed temporary paths outside generated pages, web assets and documentation.
The new security check rejects fixed paths and predictable Rust temporary joins across maintained source directories.
The VM owns private test directories. Native programs remove empty test directories at thread cleanup.
The suite confines child temporary files to a private root, including files left by failed programs.
The CLI now shares one private compiler helper for native runs and tests.
The test cases own the exact diagnostics, scheduler events, telemetry names and canonical source.

All 167 cases passed with 127 engine comparisons after moving those expectations.
Both engines rejected an invalid temporary root and recovered with private directories.
Seven input security tests and twenty STRIDE checks passed. The runtime and cluster C suites passed.
The debugger passed three end-to-end tests. The local WASM build produced 353 files without broken links.
Container rebuilds, benchmark workloads and release qualification remain open. No publication was attempted.

### Executable builtin reference and compiler identity

The [catalog test](../../../../crates/prpl-cli/tests/builtin_reference.rs) checked all 47 registered builtin examples at level 3.
It ran 45 examples through the VM, native compiler and optimized native compiler with tree shaking.
The two proof examples use `prpl prove`. The solver proved one obligation in each example.
The [reference](../../../../docs/guides/stdlib-reference.md) combines registered signatures, fixture instructions, programs and observed results.
The test refuses missing, extra, skipped, renamed and comment-only examples.
The editor check exercises Rust completion and hover builders. Browser interaction remains open.

The examples exposed missing native dispatch, numeric sorting, file handling, rounding and range allocation defects.
The queue regression forced direct VM range loops to consume one wave at a time.
The native CSV writer now uses functions available on freestanding targets.
The implementation treats `now()` as monotonic seconds and `alloc_bytes()` as a cumulative allocation counter.
LIVE-25 tracks the conflicting allocation example.

An overlapping build replaced the executable during testing. The digest check rejected that run.
After builds finished, 505 workspace tests passed without skips. See `target/delivery/builtin-final.log`.
The compiler digest remained `afb0d4667b295eb4b6c25cb7f0e7a3f72a4b6e2403f0ae2c4360aa7144b3de77` during the following checks.
All 167 conformance cases, 20 STRIDE tests and native cache checks passed.
Of 127 comparisons, 116 matched byte for byte. Eight checked fault formatting, two checked scheduling and one checked telemetry.
Eight input tests covered isolation, inventory changes, compiler replacement, symlink rejection, cache writes and recovery.
The local build pins its initial digest. Packaged checks require the release digest.
The generated site passed documentation checks. The source scan reported no leaks.
These results cover the local debug compiler. They do not qualify a release archive.

LIVE-09 through LIVE-11 still need broader target, failure and resource checks.
LIVE-13 and LIVE-15 still need browser, mutation and formal evidence.
LIVE-20 and LIVE-23 through LIVE-27 track outstanding tooling and language work.

### Expanded builtin and compiler checks

These local results supersede the 47-entry inventory above. They precede clean candidate qualification.

The Rust catalog now includes `fill` and `crc32`. All 49 entries have tested examples and generated reference sections.
Every example has a rejected call. The checker, VM, native and optimized commands reject it before replaying valid source.
The two proof examples discharge two obligations each with Z3. Ordinary builds omit proof bodies.
The guide also runs text, bits and CSV module examples. The grammar uses the allocation counter without arguments.

Chromium ran all 49 programs using the browser VM. Native LSP and Monaco checked all signatures, completions and hovers.
Browser proof checks require 32 accepted trials within 256 attempts. Unsatisfied assumptions can produce an inconclusive result.
These bounded trials cannot replace Z3. Embedded checks use a freestanding host harness and reject unsupported operations.
The standalone LLVM suite ran all 49 cases under WASI. Chromium ran 39 cases without imports.
The compiler rejected ten hosted calls on the freestanding browser target. Physical boards remain untested.

Eight catalog entries require package permissions. The tests reject missing grants and verify recovery after granting access.
An entry file can use a literal environment lookup with a default without reading the host environment.
The default applies when the package lacks environment access. Standalone files retain their existing behavior.
All 201 combinations of prior examples and language levels passed the compatibility comparison.
The formatter now handles help and invalid flags before scanning the directory.

The generated C mutation tests caught eleven constant returns across numeric, text, checksum, matrix and collection functions.
They also cover result checks, environment access, clocks, allocation counters and file reads.
Each original executable had to produce the expected output. Each mutant had to compile and exit successfully with different output.
Z3 rejected wrong list lengths and strict positivity at zero. It proved both corrected statements for nonnegative signed integers.
The solver does not model arbitrary host effects. No claim covers all runtime states or compiler mutations.

Each libFuzzer target completed 1,000 iterations with seed 151.
Four deterministic batches compared 128 typed trees against an independent evaluator.
The tests ran Tier-0, native, optimized native and sanitized C11. The sanitizer runner checks both instrumentation symbols.
Delivery checks reject missing commands, stale digests, incomplete receipts and dirty source trees.
The receipt covers catalog, fuzzing, differential and editor checks. The full delivery script must also finish successfully.
A new revision invalidates previous results. Keep this work local until review.

## Boundary and verification evidence

Each builtin fixture includes an invalid call. The catalog checks rejection and replays the corrected program.
Both engines report the division fault and source line. The minimum signed integer now survives parsing and C11 compilation.
Tests reject decimal values beyond either endpoint and hexadecimal patterns wider than 64 bits.
Four CBMC harnesses reported zero failures across 125, 1,003, 989 and 852 checks.
Mull detected 80% of mutations in the C runtime. Surviving mutations limit this evidence.
These results describe development runs. Only a successful clean delivery run produces a qualification receipt.
The receipt includes the standalone WebAssembly suite. The Rust mutation run must also pass before sealing it.

## Native object mutation review

Local revision `41d57e5` passed deep assurance. Its delivery run reached Rust mutation testing after all six editor and documentation journeys.
Nine mutations survived in the native object driver. The obsolete run stopped after 98 of 4,400 mutations.
The new tests inspect phase arguments and check errors, object order, linked results and recovery.
A PRPL program calls a second function from another object and prints 42.
The focused rerun covered both unit generation and linking. Tests caught all 29 viable mutations, including the nine original survivors.
Four mutations could not compile. No mutation timed out. The complete increment still needs a clean run.

Revision `a6da100` passed 521 workspace tests and deep assurance. Full mutation testing caught the nine previous survivors.
Removing the embedded CSV restriction survived. A new test checks the lowered load and successful recovery with local data.
That test caught the mutation. Removing assignments also caused generated loops to continue after another test failed.
The superseded run stopped after 133 results. Native test launches now bound runtime and output per channel.
A focused scalar emitter run caught 33 mutations. Two could not compile. Neither focused run qualifies the complete increment.

## External argument evaluation

A linked C counter measured four calls for two PRPL float arguments. The program returned 24.0 instead of 12.0.
The emitter now stores each argument once before converting its value. The same test observed two calls and 12.0.
It also checked boolean, text, integer and void conversions. All 15 focused external and variable mutations were detected.
The emitter selection and overload tests caught another 24 mutations. These checks used private builds outside the full campaign.

## Native execution and browser isolation

The discovery run started on `ad1571e`. It cannot qualify later fixes.
Native loop reclamation tests caught 23 mutations. Stage and CSV tests caught five.
Record checks and value exits caught four. A separate scalar selection run caught 17. One mutation could not compile.

Calling a user-defined `len` or `div` from another function could panic during native compilation.
A matching text signature silently produced the builtin result. List lowering also bypassed user functions.
Six programs now return seven on the VM, native compiler and optimized native compiler.
A text comparison evaluated two calls five times. Each call now runs once in source order.
The VM and native compiler both skip these calls in a disabled branch.

The host bridge could access workspace files when its virtual filesystem was empty.
The regression test creates a private host file and verifies that virtual reads and metadata cannot see it.
A second session cannot read the first session's output. A normal disk session still sees the host file.
The first proof seed previously left the generator at zero. It now produces distinct values reproducibly.
Bridge tests caught 70 mutations. One could not compile. VM and PIR tests caught 21. Eleven could not compile.
The rebuilt browser ran all 49 catalog programs. Browser proofs remain bounded.
The workspace passed 555 tests without the PRPL cache. Further regression tests were added afterward.
Final qualification still requires every gate on the same clean revision. No publication is authorized.

## Sequential loops and generated blocks

All 100 C11 tests passed without the PRPL cache. Both books and the conformance suite ran under ASan and UBSan.
The sequential fallback now uses one iteration for automatic waves. Explicit caps retain their declared width.
The final focused loop run caught 47 mutations. Four could not compile.
The earlier specialization run missed eight mutations. Follow-up selection and arithmetic runs caught each of those changes.
The complete increment still needs fresh mutation results.

## Cranelift and GPU regression checks

The direct PIR runner confused division by zero with signed overflow. It also printed booleans as integers.
Cranelift and diagnostic tests passed 33 cases, including recovery after malformed interactive input.
The focused Cranelift run caught 89 mutations. Sixteen could not compile.
Diagnostic tests caught all 67 selected message mutations.
The GPU and diagnostic suites passed 30 cases, including software Vulkan execution with Lavapipe.
Tests cover binary operations in three shader formats and reject invalid SPIR-V operands and headers.
The focused GPU run caught 70 mutations. Twelve could not compile.
These results do not qualify the complete increment or demonstrate physical GPU execution.

## LLVM staging and WASM validation

The backend now validates the complete core module before checking imports or replacing the destination.
The Rust helper parse_wasm_imports returns a Result so callers can distinguish malformed input from an empty import list.
The backend passed ten tests, including WebAssembly conformance, SIMD assembly and recovery after a failed profile build.
A new file reader test then checked six builds. It caught all three filesystem flag mutations missed by the preceding suite.
All 49 WASI cases passed. Chromium ran 39 standalone programs. The compiler rejected the other ten hosted calls.

## Proof diagnostics and branch joins

The CLI incorrectly proved that a list always contained one element after a branch assigned two elements.
The merge truncated the longer list. The solver now declines incompatible list lengths, record fields and value kinds.
The rebuilt CLI rejected that example. It proved unchanged text and valid floating bounds.
Division and remainder by zero now report F004. Signed overflow retains F002.
Standalone queries now include arithmetic faults and escape multiline proof names.
The SMT suite passed 24 tests. The solver subprocess test rejected local impostors, failed exits and conflicting verdicts.
The formal gate checked eight arithmetic cases with real cvc5 and Z3. All 16 formal cases passed with ten certificates.
Alive2 passed eleven positive and two negative controls. Eight dual-solver checks and three Quint models passed.
The original mutation scan timed out on a changed power bound loop. The replacement examines exactly 63 magnitude bits.
The full increment still needs fresh verification on one revision.

## WASM-Lite and gate recovery

Three new tests failed before the fixes. A range skip repeated the same iteration until fuel exhaustion.
Booleans printed as numbers. The minimum integer modulo negative one returned zero instead of trapping.
All ten WASM-Lite tests passed after correction. The final focused run caught all 43 mutations.
The formal adapter initially broke three isolated gate controls. The fixture now supplies Cargo metadata.
It rejects missing, empty, duplicate, disabled and failing adapters. All 21 delivery tests passed.
The strengthened formal gate passed with the real solver adapter, certificates, IR checks and Quint models.

### Checker and solver regression review

The checker accepted numeric predicates in direct calls to `filter`. Piped calls already rejected them.
Both forms now check the callback against the input element type.
The checker also accepted scalars for list parameters and ignored later variadic arguments.
It now checks each argument against its declared parameter, including spread lists.

A partial error check inside a conditional incorrectly narrowed the result outside that branch.
The regression reproduced a missing E006 diagnostic. Each branch now tracks handled variants in its own lexical environment.
Reassignment and shadowing clear earlier checks for that binding.

The local checker suite passed 90 tests. The SMT suite passed 25 tests.
Chromium ran all 49 catalog examples with the rebuilt WASM module. All 17 web tests passed.
The native and browser editor checks passed for all 49 signatures before the last scope change.
The workspace and mutation runs started on earlier source snapshots. They cannot qualify this revision.
The shared delivery gate still needs a complete run on one clean revision.
