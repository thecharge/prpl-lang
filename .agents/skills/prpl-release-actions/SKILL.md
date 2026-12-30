---
name: prpl-release-actions
description: Enable GitHub Actions before a PRPL release push, wait for green completion, then disable Actions again.
---

Keep GitHub Actions **disabled at rest** on `thecharge/prpl-lang` (`enabled: false`).
Open an Actions window only for an authorized release push.
Close the window right after every workflow finishes green.

## 1. Before Opening the Window

1. Finish local verification (`prpl-task verify-all`), qualification seal, and owner approval while Actions stays disabled.
2. Confirm the current state:

```sh
gh api repos/thecharge/prpl-lang/actions/permissions --jq '{enabled, allowed_actions}'
```

## 2. Open the Release Window

Enable Actions right before push with the strict allowlist (GitHub-owned and `thecharge/*` only):

```sh
gh api -X PUT repos/thecharge/prpl-lang/actions/permissions \
  -F enabled=true \
  -f allowed_actions=selected

gh api -X PUT repos/thecharge/prpl-lang/actions/permissions/selected-actions \
  -F github_owned_allowed=true \
  -F verified_allowed=false \
  -f 'patterns_allowed[]=thecharge/*'
```

## 3. Push and Publish

1. Push `main` and the release tag atomically (`git push --atomic origin main v<VERSION>`).
2. Publish GitHub Release assets and push `gh-pages` without creating a linked Git worktree.

## 4. Wait for Green Completion

Monitor `Cross-Platform Release` (`cross-release.yml`) and `pages-build-deployment` (`gh-pages`) until every run succeeds:

```sh
gh run list --limit 5 --json databaseId,workflowName,status,conclusion,url
```

Verify live endpoints after completion:
- The GitHub Release tag URL returns HTTP 200 with all archives, `SHA256SUMS.txt`, SBOM, and SLSA attestations.
- `https://prpl.sndv.xyz/` serves the new release version.

If any workflow fails, fix and re-run inside the active window. Never leave Actions enabled unattended.

## 5. Close the Release Window

Disable GitHub Actions again as soon as every release and Pages workflow succeeds:

```sh
gh api -X PUT repos/thecharge/prpl-lang/actions/permissions -F enabled=false
gh api repos/thecharge/prpl-lang/actions/permissions --jq '.enabled'
```

Confirm the output is `false`.
Disabling Actions does **not** take down the live GitHub Pages site (`https://prpl.sndv.xyz/`) or Release assets.

## 6. Aborted or Stalled Releases

If a release aborts or runners stall, cancel queued runs (`gh run cancel <RUN_ID>`).
Disable Actions (`enabled=false`) until the owner approves re-opening the window.
