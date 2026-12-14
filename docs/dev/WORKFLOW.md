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
3. `pre-push` runs unit, integration, and E2E suites, diff mutation checks, `README.md` drift checks, and auto-cleans temp caches.

### Required regression checks

Fix every discovered bug and add a test that reproduces it.
Check the fix against the original failure and the working case.
Keep each change within the [coding guidelines](../guidelines/CODING_GUIDELINES.md).
Record failures and recovery in the active OpenSpec change.

The source pre-push hook and release verifier both run `scripts/verify_delivery.sh`.
The hook builds the release CLI and tools with the packaging recipe.
The release verifier extracts all three tools from the candidate archive.
Both compare the current examples at all three levels against the previous release.
Both verify the previous archive checksum before running its tools.
Both also check the original sources from the pinned release.
The alpha.2 jq example promised a generic return type for six concrete values.
The checker now reports each invalid return once.
The corrected example declares the actual possible results and must pass the output checks.

Run all 167 frozen cases in a temporary copy.
Compare stdout and exit status on 127 VM and native replays.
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
Measure the workspace tests and frozen conformance cases together with fresh counters.
Measure at least 85 percent line coverage and 80 percent branch coverage in each core crate.
Only the coverage build enables experimental Rust branch counters for syntax, checking and PIR.
Push checks mutate Rust changes since the common ancestor with `origin/main`.
Release checks mutate the full increment since the previous tag, even after a source push.
Use a fresh Cargo build directory for each mutation campaign.
Integration tests must link the changed library, even after coverage or another checkout used the shared cache.
Keep mutation reports under `target/delivery/` so they survive cleanup without polluting the source tree.
Check typed edits and corrections through native LSP notifications and the browser editor before running the program.
Run both browser layouts and IDE recovery tests before delivery.
Verify releases from a clean checkout and confirm the same revision after all checks.

## 3. Deep Assurance and Releases

1. Run `./scripts/verify_deep.sh` before finishing a milestone for runtime mutation, fuzzing, and formal proofs.
2. Run `./scripts/verify_release.sh` before cutting a release tag or publishing GitHub Pages.
3. Run `./scripts/clean.sh --verify` to confirm zero temporary scripts or cache files remain.

## 4. Publishing GitHub Pages Locally

GitHub Actions stays disabled under issue-only governance.
Publish the verified static portal from your local machine instead:

```bash
# Preview locally first
./scripts/dev_pages.sh --port 8081

# Dry-run the GitHub Pages bundle check
./scripts/publish_pages.sh --dry-run

# Publish verified site/ (with .nojekyll) to the gh-pages branch
./scripts/publish_pages.sh
```
