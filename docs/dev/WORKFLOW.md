# Local Development Workflow

PRPL uses trunk-based local development with strict automated git hooks.
Every commit and push must leave the workspace clean.

## 1. Daily Loop

1. Pick one atomic task from the active OpenSpec change.
2. Write unit, integration, and E2E tests alongside your code.
3. Format Rust with `cargo fmt` and C11 with `clang-format`.
4. Commit with a Conventional Commit message (`feat:`, `fix:`, `docs:`, `test:`, `chore:`).
5. Push only after all local hooks pass cleanly.

## 2. What Each Hook Checks

1. `commit-msg` checks Conventional Commit syntax and keeps subjects to 20 words or fewer.
2. `pre-commit` checks staged files for formatting, clippy warnings, secrets, prose, grammar, licensing, and temporary files.
3. `pre-push` runs unit, integration, and E2E suites, diff mutation checks, `README.md` drift checks, and checks temporary files.

The commit hook checks the staged ownership policy, source, and required skill.
Push and release checks scan the full source tree.
The native formatting gate reads first-party C and C++ sources, including new files.
The commit hook reads both source and formatting rules from the Git index.
These checks run after OpenSpec changes move into the archive.

### Compiler integrity

Run the STRIDE suite with the candidate CLI. The suite also checks the actual release entry points.
Open a project with an installed compiler or set its absolute path in VS Code user settings.
Install native build tools outside the current package. Use absolute PATH entries for their directories.
Remove compiler and wrapper overrides before packaging. The guard reports the rejected variable by name.
Packaging compares the archived compiler with the digest from two matching local builds.
The release command repeats this check before uploading assets.

### Regenerate the README from tests

Edit the README examples in `docs/readme_doc_test.prpl`.
Edit introductory prose and links in `crates/prpl-config/templates/readme/`.
The generator runs the examples, starter program, and starter unit test before writing both Markdown files.
The quickstart check replays the documented commands in an empty directory.

```sh
cargo build --locked -p prpl-cli
python3 -B scripts/verify_quickstart.py target/debug/prpl --write
```

### Required regression checks

For each pull request, test the proposed revision locally with its own compiler.
Run the following checks after each update. A failed comparison blocks review.

```sh
bash scripts/verify_review.sh
```

The runner and proof checks replay the pinned alpha.7 failures and check the proposed compiler. The test inventory compares VM and native cases, names, trials, results and memory backends. Update `tests/language/test_inventory.csv` from reviewed expectations when adding a test or changing an expected result. The inventory includes intentional failures and checks published example copies against their sources.

The independent source scan and the compiler parser must both agree with the inventory.
To check the parser alone, run
`cargo test --locked -p prpl-cli --test generated_parity inventory_matches_parsed_declarations`.
For a backend difference, inspect the failing trial and its reported fields.
Compare tree and slab results before interpreting partial coverage.

The collection checks test integer lists, float lists, records, texts, maps and sets.
They run at 1,000, 2,000 and 4,000 items on each engine. They verify the contents and
reject missing measurements or peak growth above 2.5 times per doubling.
To repeat this step alone, run `python3 -B benchmarks/collection_growth/verify.py target/debug/prpl`.
Read `measurements.json` and `comparison.json` in the directory the command prints.

The generated cases compare both native build modes against the VM and independent
expected results. Fault cases also compare the error code, message, line and output
order across both streams. The fuzzer changes the operands and control flow.
Replay failures with the saved input and same compiler. The local push and release
checks also run these comparisons.

The local delivery command checks the C61 board preset and links the UART
console. Prepare ESP-IDF once (`runtime/esp32c61/README.md`) under
`target/c61-sdk` or set `PRPL_C61_SDK` to the prepared SDK directory.
This build does not open a serial port. A physical run needs separate approval.
The same gate replays both recorded UART traces on the host.
It passes their readings through the fixed-size filter on a simulated RV32 CPU.
It also links the optional button and LED firmware separately.
It checks the PRPL debounce logic and encoded pulses on the host.
Neither build opens a serial port. The console
manifest identifies the tested firmware. A new build needs separate physical
evidence if its bootloader, partition table, application or linked ELF changes.

The [language feature tests](feature-tests.md) connect each listed feature to three test tiers.
Run `python3 -B scripts/verify_feature_cases.py target/debug/prpl` to replay the named cases and check the page.

The published lessons live in `docs/books_doc_test.prpl`.
Their required targets live in `docs/books_doc_test.lessons.toml`.
Edit the test and its fixture when a lesson changes.
Run these commands from the repository root.

```sh
cargo build --locked -p prpl-cli
target/debug/prpl doc docs/books_doc_test.prpl
python3 -B scripts/verify_language_book.py target/debug/prpl
python3 -B tests/hooks/test_language_book.py target/debug/prpl
```

Pre-commit checks staged lessons, fixtures, and generated pages when these paths change.
Push and release rebuild both books with their candidate CLI.

Fix every discovered bug and add a test that reproduces it.
Check the fix against the original failure and the working case.
Keep each change within the [coding guidelines](../guidelines/CODING_GUIDELINES.md).
Record failures and recovery in the active OpenSpec change.

The source pre-push hook and release verifier both run `scripts/verify_delivery.sh`.
The hook builds the release CLI and tools with the packaging recipe.
The release verifier extracts the compiler, `prpl-grep`, `prpl-jq` and `prpl-task` from the candidate archive.
Regenerate the syntax reference and both books with `prpl doc docs/books_doc_test.prpl`.
Run `python3 -B tests/hooks/test_language_book.py target/debug/prpl` to check missing lessons, native examples, and staged changes.
Both compare the current examples at all three levels against the previous release.
Both verify the previous archive checksum before running its tools.
Both also check the original sources from the pinned release.
Alpha.7 requires backticks for PRPL text. CSV data keeps its field quoting rules.
The inventory in `tests/language/alpha7_backticks.csv` pins 222 alpha.6 source and level combinations.
Each original must pass alpha.6 and produce E001 at the listed quote location under alpha.7.
Each migrated copy must pass alpha.7 at the same level.
All other previously accepted originals must still pass unchanged.
The verifier checks the inventory digest and records the required diagnostics.
This contract applies only to the alpha.6 to alpha.7 transition.
The alpha.2 jq example promised a generic return type for six concrete values.
The checker now reports each invalid return once.
The corrected example declares the actual possible results and must pass the output checks.

Run every case listed in `tests/language/conformance/inventory.csv` with the selected compiler.
Use a fresh working directory and disable native cache reads and writes.
Check the compiler digest before and after the suite.
Keep test sources and expected results in the repository. Clean up generated files after each run.
Compare stdout and exit status for every run case on both engines.
Check runtime fault messages, scheduler traces, and span relationships separately when the engines use different formats.
Any unexpected difference stops delivery.

Check exact output on ten paired grep and JSON runs.
Keep every sample in `target/delivery/`.
Compare median elapsed times against the larger of five percent and twice the baseline median absolute percentage deviation.
Investigate regressions and repeat the full comparison on this machine before release.
Keep failed samples and record recovery with the same binaries and workload.
Another machine may help diagnose variation, but remains optional for development, push checks, and releases.
Build release binaries twice in separate clean directories on this machine and compare their hashes.
Never average away a failed output or memory limit.

Run the live HTTP comparison and the capped 30-second test.
Match the published replay to the compiler, server, reference, and load generator.
Run the example, security, proof, coverage, and web mutation checks in the same chain.
Each core crate must meet both coverage floors independently.
Measure the workspace tests and language cases together with fresh counters.
Measure at least 85 percent line coverage and 80 percent branch coverage in each core crate.
Coverage includes syntax, checking, PIR, diagnostics, and configuration.
Only the coverage build enables experimental Rust branch counters.
Each coverage run removes its private compiler outputs and intermediate objects after recording the results.
Push checks mutate Rust changes since the common ancestor with `origin/main`.
Release checks mutate the full increment since the previous tag, even after a source push.
Use a fresh Cargo build directory for each mutation campaign.
Integration tests must link the changed library, even after coverage or another checkout used the shared cache.
Keep release mutation reports under `target/qualification/rust-mutations/` and push reports under `target/delivery/`.
Push and release checks run the SMT, IR refinement, and Quint suites.
See the [formal check reference](formal-checks.md) for proof inputs, commands, and runtime loop limits.
A missing verifier blocks delivery.
Check typed edits and corrections through native LSP notifications and the browser editor before running the program.
Run both browser layouts and IDE recovery tests before delivery.
Verify releases from a clean checkout and confirm the same revision after all checks.

## 3. Deep Assurance and Releases

Prepare Docker and vendored Z3 outside the release clock. Repeat preparation when their inputs change.
Run the mutation command separately on clean local main. Wait for a passing result before starting the rehearsal.

```bash
python3 -B scripts/toolchain_cache.py prepare
python3 -B scripts/native_dependency.py prepare
python3 -B scripts/mutation_qualification.py qualify --jobs 2
python3 -B scripts/mutation_qualification.py verify
./scripts/measure_packaging.sh
./release.sh --dry-run
```

Preparation stores authenticated results under `target/qualification/`. Keep the private key in `~/.local/state/prpl/qualification/` on this machine.
The key protects local reports against edits. Anyone controlling that account can replace both the key and reports.
The gate rejects missing evidence and changed commits, tools, images or results.
Workers build separate source copies and test every selected mutation after a passing baseline.
Each worker keeps private incremental builds until its campaign ends.
Mutation builds omit debug symbols. They keep assertions and integer overflow checks.
Workers divide available CPUs between builds and tests. Quick tests run before costly catalog and sanitizer tests.
Run `python3 -B scripts/measure_mutations.py` to compare the original and updated runners on the alpha.5 benchmark.
Compare elapsed time, worker time, test names and mutation outcomes under `target/delivery/mutation-speed-*/`.
This benchmark cannot approve a release.
The release builds run concurrently in empty directories. Both link the same verified read-only Z3 archive.
Their compiler bytes and SHA-256 values must match. Actual pushes still run their hooks.
Run `target/bin/prpl-task verify-all` to check prerequisites, qualify mutations and run the full distribution checks.
The mutation campaign has a 20-minute limit. The rehearsal has a separate one-hour limit and never publishes.
Report full test time separately. Keep every check. A timeout blocks publication.

Keep the rehearsal files under `dist/rehearsals/`, `target/delivery/` and `target/qualification/` together.
Only a clean, complete rehearsal without extra attachments can qualify for reuse.
Get approval for publication and the temporary Pages worktree before running the following command.

```bash
PRPL_ALLOW_PAGES_WORKTREE=1 target/bin/prpl-task release-publish --sla 120
```

The publication task uses `--reuse-rehearsal`. Its 120-second limit includes cleanup.
Record the total time from preparation through live verification as well.
This option checks the original commit, environment, tool versions, reports and release files before copying them.
Changed or missing evidence stops publication. The command still checks prerequisites, provenance and checksums, and runs push hooks.
Read stage times, disk usage and cleanup results under `target/delivery/`.
Run `./scripts/clean.sh --verify` to check for stray files.

## 4. Publishing GitHub Pages Locally

GitHub Actions stays disabled under issue-only governance.
Publish the verified static portal from your local machine instead:

```bash
# Preview locally first
./scripts/dev_pages.sh --port 8081

# Dry-run the GitHub Pages bundle check
./scripts/publish_pages.sh --dry-run

# Get explicit approval for publication and the temporary Pages worktree first.
./scripts/publish_pages.sh --allow-pages-worktree
```
