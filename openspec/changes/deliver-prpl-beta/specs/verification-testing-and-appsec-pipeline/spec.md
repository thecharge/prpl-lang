## ADDED Requirements

### Requirement: Compiler integrity before release
The release SHALL reject compiler substitution during editor startup, native driver selection, packaging, and archive verification.
The pre-push and release gates SHALL execute positive and negative security cases.

#### Scenario: An opened project supplies an editor compiler
- **WHEN** a project provides an executable or a workspace compiler setting
- **THEN** automatic discovery ignores both for the language server and debugger
- **AND** an explicit absolute user setting can select a development compiler

#### Scenario: A native build searches for its driver
- **WHEN** only relative or current-package PATH entries supply a compiler
- **THEN** native compilation fails before running that compiler
- **AND** restoring the installed driver permits compilation

#### Scenario: Release compilation or packaging changes compiler identity
- **WHEN** an inherited compiler wrapper selects a different tool
- **THEN** release verification stops before compilation
- **WHEN** the archive differs from the independent local compiler build
- **THEN** asset verification fails even when the archive matches its own metadata

### Requirement: Executable delivery contracts
The local delivery chain SHALL check public examples, configuration defaults, command references, and documented editor behavior with the candidate.
Every external complexity exception SHALL identify its supplier, scope, justification, and replacement check.

#### Scenario: An example or reference drifts
- **WHEN** a published example fails formatting or a public reference disagrees with the candidate
- **THEN** the delivery check fails and identifies the affected input
- **AND** restoring the tested input makes the same check pass

#### Scenario: A vendor exception lacks evidence
- **WHEN** an external package lacks an approved justification and a passing replacement check
- **THEN** its findings remain subject to the existing limit

### Requirement: Honest 5-state proof reporting across CLI, JSON, and Browser IDE (`Gap 04`)
PRPL verification outputs across CLI, JSON reports, Browser WASM IDE (`prpl-wasm-web/src/lib.rs`), and Playwright E2E tests SHALL use a strict 5-state model: `PROVED` (formal SMT/solver proof), `REFUTED` (executed counterexample), `SAMPLED` (bounded trial execution such as 32 Browser VM runs), `UNKNOWN` (solver timeout/undecidable), and `UNMEASURED` (no eligible checks). Browser trial sampling SHALL NEVER be labeled `PROVED`.

#### Scenario: Browser IDE labels 32-trial checks `SAMPLED` and rejects false invariants (`B10e`)
- **WHEN** true, false, overflow, and undecidable `prove` blocks execute in CLI SMT mode and in the Browser IDE
- **THEN** CLI distinguishes `PROVED`, `REFUTED` (with verified counterexample), and `UNKNOWN`, corrupted proof certificates fail verification, and the Browser IDE labels bounded VM runs `SAMPLED` (never `PROVED`) and flags false invariants as `REFUTED`.

### Requirement: Green-baseline mutation testing, non-empty denominators, and E2E child propagation (`Gap 04`, `Gap 38`)
`prpl mutate` (`prpl-test/src/mutate.rs`) SHALL:
1. Run the unmutated baseline test suite first and exit non-zero immediately if the baseline already fails.
2. Report `killed`, `survived`, `invalid`, `timed_out`, and `excluded` counts separately with explicit exclusion reasons; `0` eligible mutants SHALL report `UNMEASURED` and exit non-zero (never `100.0%`).
3. Propagate coverage and mutant execution into child binaries launched via `testing.run("child.prpl")` (with aligned `.exit` result field) so E2E child tests kill real mutants and report non-zero production coverage.

#### Scenario: Failing baseline, zero-mutant package, and E2E child mutant kill (`B10c`, `B10f`)
- **WHEN** `prpl mutate` runs on a broken baseline, on a zero-mutant file, and on an `@e2e` suite invoking `testing.run("child.prpl")`
- **THEN** the broken baseline and zero-mutant package both fail non-zero (never reporting `100%`), while the E2E child test records non-zero production coverage and kills seeded mutations in `child.prpl`.

### Requirement: Strict `prpl test` tier validation, truthful engine reporting, and configurable fuzzing (`Gap 36`)
`prpl test` (`commands_test_doc.rs`) SHALL:
- Reject invalid `--tier <name>` arguments with non-zero exit instead of running all tiers.
- Exit non-zero when a required tier selector matches `0` tests (e.g., `--ci --tier e2e` or `--tier e2e` on a project with no `@e2e` tests).
- Report only the actually executed engine (`VM` or `native C11`, never claiming both under `--vm`).
- Accept configurable `--seed` and `--count` flags for `--fuzz` instead of hardcoding `seed=1, count=50`.
- Reject `prpl doc` generation non-zero when `0` doc tests match.
- Run snapshot-update tests in disposable temp directories so workspace test runs never dirty tracked snapshot files (`Gap 21`).

#### Scenario: Invalid/empty tier, VM engine label, and fuzz seed reproducibility (`B10a`, `B10b`, `B10d`)
- **WHEN** `prpl test --vm --tier bad`, `prpl test --ci --tier e2e` (with 0 E2E tests), `prpl test --vm`, and `prpl test --fuzz --seed 42 --count 100` execute
- **THEN** invalid and empty tiers exit non-zero, `--vm` output reports VM only, fuzzing honors seed `42` and executes `100` trials reproducing saved counterexamples, and `git status` remains clean after running workspace tests.

### Requirement: Single-candidate coherent verification gate and frozen inventories (`Gap 18`, `Gap 21`)
`scripts/verify_deep.sh`, `scripts/verify_wasm_targets.sh`, and `scripts/verify_release.sh` SHALL:
- Freeze and assert expected test, tool, and WASM fixture inventories first (eliminating the 4 silently skipped missing WASM fixtures `bas_arith`, `bas_strings`, `board_cap`, `fn_closures` and forbidding empty `nextest` passes).
- Run docs, security, examples, benchmarks, and container IDE checks against the exact packaged release candidate binary identified by SHA-256 (eliminating release vs debug `prpl doc --readme --check` drift).
- Recompute benchmark verdicts from the candidate binary instead of trusting stale saved JSON reports.

#### Scenario: Missing WASM fixture or stale benchmark report stops the release gate (`B01b`, `B14a`, `B14c`, `B23a`)
- **WHEN** `verify_wasm_targets.sh` or `verify_release.sh` runs on a clean disposable checkout and a negative control removes one expected fixture or substitutes a benchmark report from an earlier commit
- **THEN** both controls halt the release gate non-zero, restoring the candidate inputs passes all stages cleanly, and a machine-readable stage manifest binds every receipt to the single candidate SHA-256.

### Requirement: Preserve source ownership after archival

The project SHALL keep ownership rules in its coding guide, repository skill, and local delivery gates.
Archiving a change SHALL preserve all three.
Language diagnostics SHALL use the diagnostics catalog.
Shared constants, settings, and reusable Rust fixtures SHALL use their designated packages.
Other implementation languages SHALL apply equivalent ownership checks to their consumers.

#### Scenario: An archived rule still blocks delivery

- **WHEN** a staged change duplicates a catalog message or shared setting outside its owner
- **THEN** the commit hook rejects the staged source, even when the working copy contains a correction
- **AND** release verification rejects existing violations anywhere in the candidate
- **AND** corrected code must pass the existing formatting, coverage, mutation and formal checks

### Requirement: Bounded delivery with verified reuse
Execution, verification and publication SHALL share one wall-clock limit of 1,800 seconds on the development host.
The limit includes in-gate setup, queues, builds, hooks, tests, packaging, uploads, verification and cleanup.
The pipeline SHALL report each stage, duration, execution count, cache decision and result.
Timeout, interruption, missing checks and partial evidence SHALL block qualification.
The pipeline SHALL stop owned work and clean temporary files, containers, images, networks and volumes.
It SHALL preserve unrelated work and retain evidence of failures.

#### Scenario: Another stage requires an identical check
- **WHEN** a later stage requests a completed check with byte-identical inputs
- **THEN** it SHALL validate and reuse successful evidence without repeating the check.
- **AND** the identity SHALL cover source, tools, policy, environment, arguments, test inputs and relevant artifact digests.
- **AND** changed, incomplete, untrusted or corrupt evidence SHALL require fresh verification.
- **AND** independent reproducibility builds and repeat benchmark trials SHALL keep distinct identities.

#### Scenario: Mutation workers execute concurrently
- **WHEN** the operator selects a positive worker count
- **THEN** Cargo SHALL honor it with independent build products for each worker.
- **AND** invalid counts SHALL fail before starting builds.
- **AND** every selected mutation SHALL have an outcome before success.

#### Scenario: Delivery exceeds the budget
- **WHEN** the shared deadline expires during any stage
- **THEN** the supervisor SHALL terminate owned work, record failure and block subsequent publication.
- **AND** a partial timing or projected speedup SHALL never qualify the full pipeline.

### Requirement: Prepare immutable release inputs before the timed gate
The release SHALL verify prepared dependencies and Rust mutation results before running the eleven distribution stages.
Preparation and asynchronous qualification SHALL run separately. Report their durations separately from the 1,800-second gate.
All remaining execution, verification, publication and cleanup SHALL share the deadline.
Real pushes SHALL keep their hooks. A rehearsal SHALL never publish.

#### Scenario: Reuse the verification toolchain
- **WHEN** preparation builds the verification image
- **THEN** its tag SHALL identify the Dockerfile and all local toolchain inputs by SHA-256
- **AND** the gate SHALL verify the authenticated local image ID in under 15 seconds without rebuilding or pulling
- **AND** cleanup SHALL preserve that image and remove temporary resources

#### Scenario: Package two independent builds
- **WHEN** the gate packages the compiler
- **THEN** two concurrent builds SHALL start in separate empty directories
- **AND** only authenticated read-only native dependencies may be shared
- **AND** mismatched binaries, modified dependencies or either failed build SHALL block packaging
- **AND** the measured packaging time SHALL drop at least 40 percent against the completed 826.238-second reference

#### Scenario: Qualify every selected Rust mutation outside the deadline
- **WHEN** the separate command completes the full release diff and its passing baseline
- **THEN** it SHALL authenticate the commit, tree, diff, test policy, tools, complete inventory and outcomes
- **AND** verification SHALL take seconds without executing the campaign again
- **AND** missing, stale, tampered, incomplete, missed or timed-out results SHALL block the gate
- **AND** no full rehearsal may start before all three changes are committed and independently verified

#### Scenario: Accelerate Rust qualification without dropping checks
- **WHEN** mutation workers compile and test the release diff
- **THEN** each worker SHALL keep its own incremental artifacts and reuse only its own Rust build outputs
- **AND** nested compiler and test parallelism SHALL respect the available CPU budget
- **AND** scheduling SHALL prioritize fast tests without removing any test or changing failure criteria
- **AND** timing comparisons SHALL use identical mutation names, baseline test identities and outcomes
- **AND** partial timings SHALL never authorize a release or replace full qualification

#### Scenario: Schedule an observed detector before unrelated test binaries
- **WHEN** a previous run identifies a test that detected a mutation
- **THEN** the worker MAY build and run that target first after a complete passing baseline
- **AND** only a fresh matching test failure may stop that mutation early
- **AND** missing, invalid or unsuccessful predictions SHALL fall back to normal compilation and testing
- **AND** historical outcomes SHALL never supply a verdict, executable, compiler path or command
- **AND** every selected mutation SHALL appear in the final inventory, including slow cases

### Requirement: Reuse the reviewed local distribution

A clean rehearsal SHALL retain its exact candidate files for later review.
Only a complete rehearsal with successful cleanup inside the shared deadline MAY authorize distribution reuse.
The release SHALL still require publication authorization and run the real push hooks.

#### Scenario: An operator selects a previously verified rehearsal

- **WHEN** an operator requests reuse of the reviewed distribution
- **THEN** the release SHALL authenticate the local evidence and compare every retained file
- **AND** it SHALL require matching source, tools, settings, policy, mutation qualification and compiler identity
- **AND** it SHALL reject missing, changed, incomplete, failed or over-budget evidence before publication
- **AND** it SHALL recheck checksums and provenance on the copied files.

### Requirement: Complete mutation testing within twenty minutes
Each push and release Rust mutation campaign SHALL finish within 1,200 seconds on the development host.
The clock SHALL include inventory, baseline, compilation, execution, worker shutdown and result validation.
The full increment SHALL retain every selected mutation and the complete baseline test inventory.

#### Scenario: An incomplete or late run cannot qualify a release
- **WHEN** a campaign exceeds its budget or cannot account for every selected mutation
- **THEN** the driver SHALL stop its workers and fail without issuing a new qualification receipt
- **AND** release verification SHALL reject a receipt without authenticated elapsed time and the current limit

#### Scenario: Use idle compilation slots during baseline preparation
- **WHEN** a single baseline build compiles multiple packages before parallel mutation testing
- **THEN** it MAY use the full host CPU budget
- **AND** concurrent mutation workers SHALL retain separate build directories and bounded job counts

#### Scenario: Learn a detector while testing a package
- **WHEN** another mutation affects the same source file during this campaign
- **THEN** the driver MAY prioritize a target observed failing in that file or a matching integration target
- **AND** it SHALL require a fresh failure in that target before crediting detection
- **AND** a missing, invalid or inconclusive hint SHALL fall back to the full package
- **AND** it SHALL never transfer executable files or test results between workers

#### Scenario: Isolate mutation fixtures
- **WHEN** temporary packages run under a checkout's ignored output directory
- **THEN** Git SHALL discover repositories inside the scratch directory and exclude the parent checkout
- **AND** the sole multi-package baseline MAY use the full test thread budget before workers start

#### Scenario: Compile each changed package in one mutation worker
- **WHEN** release qualification assigns packages to concurrent workers
- **THEN** each package SHALL belong to exactly one worker with private build outputs
- **AND** every worker SHALL run its full baseline without skipped tests
- **AND** combined mutation names SHALL equal the independent release inventory, including multiplicity
- **AND** verification SHALL authenticate each worker's baseline and reports under the original campaign deadline
