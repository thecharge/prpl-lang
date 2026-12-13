## ADDED Requirements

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
