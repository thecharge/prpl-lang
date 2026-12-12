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
2. `pre-commit` runs in under 30 seconds on staged files: format, clippy, Gitleaks, Vale, GBNF, licenses, and zero-junk checks.
3. `pre-push` runs unit, integration, and E2E suites, diff mutation checks, `README.md` drift checks, and auto-cleans temp caches.

## 3. Deep Assurance and Releases

1. Run `./scripts/verify_deep.sh` before finishing a milestone to run full mutation, fuzzing, and formal proofs.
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
