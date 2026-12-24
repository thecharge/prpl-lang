# Stage 2 local verification

Keep these findings and their supporting cases in private review until a fixed release ships. All runs here use temporary packages, synthetic inputs and loopback servers. The goal is to repair all 45 sections on local main. Keep all nine gates in order and all open requirements in alpha.8. No GitHub Actions, device access, publication, tag or push is part of this verification.

## Package checks and data handling

On December 23, the Linux debug build `aa36ef106a864e098b079cc31d7f26ade297d49bddb319c702bf7c9937243bec` passed the following checks with the compiler cache disabled. The paired tests verify the released alpha.7 executable `792c781b74b2c2a637b742bd87cdbc6adc43123b46791ce1453f600d3deb6544` before and after each group. The compiler version label still follows the workspace until release qualification.

- SEC1–4 and SEC6, tasks 1.218–225. `tests/hooks/test_policy_review.py` passed six tests including the SEC5 pair. The release already rejected a direct private call in the tested case. The transitive case reproduced the difference. `test_package_policy.py` passed 19 tests. The package checks cover narrower grants on either side, aliases, a diamond in both orders, file and network operations, foreign declarations, call and pipeline spellings, private symbols, shadowing, public wrappers, type aliases, nested folders, enum qualification and ambiguity. Failures check file and line in JSON, refusal before execution or build output and repaired forms. The guide's package sample runs in the VM and both native modes. The guide defines the scope of compile-time checks and process-wide file grants.
- SEC3. `crates/prpl-lsp/tests/package_policy.rs` tests malformed root and imported manifests, editor changes and repairs. The three groups initially failed. Replays include unopened imports and unsaved content. An absent manifest and an unreadable manifest have distinct outcomes.
- SEC5, tasks 1.269–270. The release accepted the two reported cases. The new checker diagnosed E016 at the operation and accepted parameter binding in all three modes. `crates/prpl-check/tests/taint_flow.rs` went from four failing groups to four passing. Coverage includes receiver chains, argument flow, closures, records, interpolation, calls in reverse declaration order, loop effects across iterations, skip and stop, shadowed locals, empty loops and safe overwrites. Both forms of the parameterized query check the statement separately from bound values.
- OBS2, task 1.259. `test_log_redaction.py` recorded six failures on the old native implementation and passed all four groups after the fix. Both the returned text and emitted event preserve ordinary siblings, escapes and repeated nested objects. The caller's input and ordinary JSON remain unchanged. The field key list is shared with the VM. The 400-line `cap 8` case checks the VM and both C11 modes. C11 can select ordered execution for this effectful loop. A separate harness, `log_workers.c`, starts eight synchronized native threads calling the actual generated PRPL function and checks 400 distinct JSON events with address and undefined-behavior sanitizers enabled.
- B1 and B12. All three `FileGrants` tests in `test_engine_contracts.py` and all three `test_nested_validation.py` tests passed. The latter checks inline and named schemas, field paths and recovery, including real HTTP 400 and 201 responses for the same handler across VM, native and optimized native.
- The package, syntax, configuration, web, editor and checker suites plus the CLI embedded and security tests produced 356 passes. Ownership, complexity, length, workspace Clippy with warnings denied and native formatting passed.

For reproduction set `PRPL_BIN` to the candidate executable and `PRPL_BASELINE_BIN` to the verified release. Pass the candidate path as the first positional argument to `test_package_policy.py`, `test_engine_contracts.py` and `test_nested_validation.py`. Local logs are in `target/review.TsZHX7m9/policy-all1.log` and `policy-rust-wide1.log`. Later input changes require another run.

## Numeric reduction inputs

Tasks 1.118 and 1.119 cover T1.1. On the released compiler the reported mapped cast passed `check`. On the intermediate build `aa36ef106a864e098b079cc31d7f26ade297d49bddb319c702bf7c9937243bec`, the new checker assertions failed in 38 cases. Its runtime already rejected invalid dynamic values. No unchecked arithmetic on the release was needed to establish the compile-time difference.

On `e464626366f54def710976686325084f3ebd676adddb71c5d7bbb4bca3dc8542` all five groups in `tests/hooks/test_reduction_inputs.py` passed. The checker preserves error alternatives in callback returns, ternary joins, loop yields and nested collectors. The 38 refusals cover free and member calls, a pipe, lambdas, named callbacks, spreads and intermediate operations. Each refusal requires E005 at the reduction and a message naming ValidationError. The repaired programs produce the expected sum and mean. Each of four invalid dynamic lists was sent to each of three operations. VM, ordinary C11 and optimized C11 produced F003 on line 3 with empty output. A later valid dynamic sum printed 6. The three invalid cast programs also ran as generated C with AddressSanitizer and UndefinedBehaviorSanitizer. Reproduce with `PRPL_BIN` and `PRPL_BASELINE_BIN` as above. See `reductions-before.log` and `reductions-2.log`.

## Linked program regression checks

The first combined run (`policy-review-all.log`) failed in the grep and vector server suites. `policy-corpus1.json` identified five newly rejected files including the benchmark and site copies. The repair separates read-only searches from write paths, propagates errors and taint through early returns, preserves the masks of individual generic and variadic arguments and observes sink-specific validation across function calls. A separate static walk retains source checks in unreachable code. The journal now validates its generated segment name with `fs.safe_path`. The project archive changed only in `server/journal.prpl` and all 36 members match the source tree.

The added control groups failed first in `flow3-before.log` and `flow-position-before.log`. All 14 checker control groups passed after the repair. On `d0eaafaa3f11d357bd67cf672f3765a5e62a9ecefaab5edce3c0ffc378f7d4d8` both affected suites passed again (`flow-position2.log`). Diagnostics for sibling and dependency sources name their own file rather than the entry point. The broader Rust checks passed 361 tests with no reported ownership, length, complexity, lint or C formatting violations (`policy-rust-wide3.log`).

`policy-corpus3.json` compares the Trust release-profile build `878785d529934c5dffb5b32e630c44dda83e6be7179152c8dfa2cd7a0c5830a4` with that debug build using `check --json` on the same updated sources. Of 787 files, both accepted 560 and both rejected 227. This is a comparison of exit statuses, including negative fixtures and files checked outside their entry-point context. Full example qualification remains in stage 5.

## Boundary and recovery checks

The larger review exposed two additional problems. The first six fixed-array cases failed 16 engine assertions in `policy-fixed-before.log`. Array casts now retain each axis in PIR, share runtime shape checks with bindings and validate each element against its original type. The test in `prpl-pir/tests/array_layout.rs` inspects the recorded axes and both endpoints before emission. Generic overload selection in a mapped callback also rejected a valid program. The new positive and fallible overload tests cover this case in `argument_contracts.rs`.

The Linux release-profile development build `d973d8eff7ca38a55888c820738040fcd2a165057bd47c2ebc0171d65cdf0d5b` passed these checks on December 23.

- `policy-release3.log` records all eight paired controls, 21 package tests, three editor and 14 checker checks, four log groups, five reduction groups, five nested boundary groups and three file-grant tests. The conformance corpus returned 167 of 167, with 141 of 141 VM and C11 comparisons accepted.
- `policy-http3.log` verifies both live handler groups. Each engine served 14 requests, recorded six successful handler entries and returned the expected error status and body on eight invalid requests. The second group alternates invalid and corrected nested rows. The VM, native and optimized native executions each used a new loopback server.
- `policy-sanitized3.log` covers a second row with a bad optional score, Unicode tag, matrix element and row length. Each test checks the exact field path followed by successful recovery under ASan and UBSan. `policy-matrix3.log` replays the matrix element case through the permanent test.
- `policy-levels3.log` compares exit status on 787 sources per level with the Trust release-profile build. Levels 1, 2 and 3 accepted 291, 637 and 423 files respectively. No file changed outcome. The corpus includes negative tests.
- `policy-archive3.log` repeats the VM and native archive and restore checks, including the instrumented C11 archive suite. Both cold restores recovered two collections, all 10,001 points and the integer index.

The broader `policy-back3.log` recorded 433 passes and two failed C11 tests. Both expected the simple emitter for cases with deferred work. Stage 4 must reconcile `simple_sync_lib_statemachine_and_schemata_full_semantics` and `c11_schemata_and_statemachine_assertions` with fault cleanup and keep coverage of both emitters.

## Project snapshots

Removing the root workspace manifest from a virtual two-package fixture made the editor and browser lose diagnostics for declared local dependencies. The same problem affected a subdirectory below the entry package. The old resolver failed three of five package tests, two of five editor tests and one of two browser project tests in `policy-snapshot-invalid-before.log`, `policy-lsp-nested-before.log` and `policy-web-snapshot-before.log`. The browser check and compile controls run before invoking the VM.

A virtual project now follows explicit path dependencies inside the supplied file map. It resolves relative paths locally and stops at unavailable or invalid metadata. The disk-backed editor remains restricted to declared workspace members. The editor follows nested manifest edits and their repairs without refreshing unrelated documents. The five package, five editor and two browser tests all passed in `policy-snapshot-after.log`.

`web/test_package_policy.mjs` invokes the actual compiler exports for invalid and corrected programs. It passed on `fd61972a61c638f983e16c4504b8c47109679428edf1b8e171881260cd36bb42` in `policy-web5final.log`. In a separate Chromium 156.0.8078.47 replay of the same WebAssembly module, all six cases passed. With and without a workspace, the check, VM and WASM-lite compiler agreed on the two errors. Corrected programs printed `true` in the VM. The browser exercised a private build. The shipped IDE bundle still needs the release rebuild and delivery gate.

`policy-levels5.log` repeated the three 787-source comparisons on Linux release-profile CLI `93b121404398003e1eb89ab990a614457f6f233fdc319c287f5435e55422dd34`. The same 291, 637 and 423 programs passed. `policy-hooks5.log` passed the gate removal and recovery controls, scope audit, strict OpenSpec validation and whitespace checks.

## Cross-target replay on December 23

The Linux release-profile CLI used for this replay was `d1f5d568ef37e8a9f1e26286e67838e543f9cfa702c078c651ce9ad5dcee1bb0`. Its version string still comes from the current workspace.

- `policy-release6.log` passed eight paired groups, 22 package controls, five virtual-package tests, two web project tests, five editor tests, 14 checker tests, four logging groups, six reduction groups, six nested validation groups and three file-grant groups. The compiler checksum matched after each suite. All 167 conformance fixtures passed with 141 VM and C11 comparisons. Of these comparisons, 124 matched directly, 14 matched test results, two matched scheduler traces and one matched telemetry.
- `policy-levels6.log` compared all 789 source files at each level with the Stage 1 release-profile CLI. Both accepted 293 files at level 1, 639 at level 2 and 425 at level 3. No file changed status between compilers. `policy-wide6.log` passed 378 Rust tests, ownership, complexity, length, workspace Clippy with warnings denied and native formatting.
- `policy-wasi-val-before.log` showed that WASI was using an output function only present in the browser runtime. The two targets now choose between the hosted and freestanding stream writers. `policy-compiled6.log` passed the new LLVM regression and all six embedded and container tests. `policy-wasm6.log` ran 14 cases through Wasmtime 29.0.1 and Chromium. Each target matched exit code, stdout and stderr. This includes `rows[1].samples[1][1]`, successful recovery and an invalid dynamic reduction with F003 at line 3 and empty stdout. The browser runner now requires an explicit recorded exit code when it catches a WebAssembly trap.
- `policy-abi5b.log` recorded GCC's failure to compile the empty format path with strict freestanding flags. The parser now returns the default format for an empty string before reading a second byte. `test_reduction_inputs.py` tests all three dynamic reductions under LLVM, browser WebAssembly and host execution of C emitted for the C61 preset. The host calls `prpl_emb_set_trap_hook` to capture the embedded exit status. The browser adapter reads `prpl_exit_code`. A trap alone cannot satisfy these assertions.
- `policy-qemufault6.log` passed separate bare ELF links on ARM Cortex-M4 and RV32 and 27 QEMU Linux user-mode runs. Nine programs matched the VM on ARM, RV32 and RV64, including a nested recovery and a controlled fault. `policy-mcu6.log` records an ESP32-C61 preset RISC-V relocatable object of 98,068 bytes, SHA-256 `667afd5a794dfd8713363cab1613e8e38c0805d53063c6481aa614dd578de117`. It also checks the generated C with the host compiler. Device execution remains open in section 44.
- `policy-web6.log` repeated the six browser cases and the web export checks, including all three dynamic refusals in the WebAssembly VM. The web module retained its prior digest. WASM-lite explicitly declines the dynamic list program. Its preflight tests cover checker and permission errors.
- `policy-multimem6.log` ran the two loopback suites against explicit tree, slab, optimized slab and LLVM builds. `policy-three6.log` checked the engine header and both sanitizer symbols for tree, slab and heap on the log, corrected matrix and dynamic failure inputs.

## Combined Stage 2 gate on December 23

The local gate passed. `target/review.TsZHX7m9/policy-review6.log` records
`scripts/verify_review.sh` and the final compiler identity check for SHA-256
`4ddfbf9d3d2e3df0f77b1129470a16afd67f094147e293ed64a85ccf6b494616`.
It replayed Trust, including 1,054 trials in each of four engine and memory
combinations across 127 suites, generated parity, the fuzz selections and
36 growth points in `target/delivery/growth.61k52ssy`. The private checks
passed all eight paired controls, 22 package tests, the linked Rust suites,
four logging tests, six reduction tests, six validation tests and three
file grant tests. These cover both rejection and recovery.

`policy-instrument6.log` records the release-profile replay with instrumented
tree, slab and heap C. `policy-faults6final.log` passed eight LLVM tests,
including exact status and both output streams for 57 WASI and 53 browser
cases against the VM. The WASI adapter requires a recorded guest status.
`policy-negative6.log` records rejection of deliberately altered results.
`policy-check6.log` passed the gate wiring, scope, strict OpenSpec, both
Git whitespace checks, standards, workspace Clippy and native formatting.

Carry the numeric mutation helpers' volatile qualifier warnings from
`policy-archive1.log` and the two simple-emitter failures from `policy-back3.log`
into the Stage 4 cleanup and mutable argument tests. The Stage 2 results
do not qualify those paths or a distribution. Keep the findings private.
