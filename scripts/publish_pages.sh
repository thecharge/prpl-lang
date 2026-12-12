#!/usr/bin/env bash
# Local-first GitHub Pages publisher for PRPL (`site/` -> `gh-pages` branch).
# Because GitHub Actions is disabled by repository governance, Pages deploys directly
# from a verified local build of `site/` (including `site/.nojekyll`).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DRY_RUN=0
REMOTE="origin"
BRANCH="gh-pages"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --dry-run) DRY_RUN=1; shift ;;
        --remote) REMOTE="$2"; shift 2 ;;
        --branch) BRANCH="$2"; shift 2 ;;
        -h|--help)
            echo "Usage: $0 [--dry-run] [--remote origin] [--branch gh-pages]"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
done

echo "==> Rebuilding and verifying site/ bundle"
python3 scripts/generate_web_bundle_data.py
python3 scripts/build_pages.py --check-links

if [[ ! -f "$ROOT/site/.nojekyll" ]]; then
    echo "FAIL: site/.nojekyll missing from built bundle" >&2
    exit 1
fi
if [[ ! -f "$ROOT/site/benchmarks.html" || ! -f "$ROOT/site/ide/index.html" ]]; then
    echo "FAIL: required portal pages missing in site/" >&2
    exit 1
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
    FILE_COUNT="$(find "$ROOT/site" -type f | wc -l)"
    echo "DRY RUN OK: verified $FILE_COUNT files in site/ ready for $REMOTE/$BRANCH."
    exit 0
fi

TMP_WT="$(mktemp -d)"
cleanup() {
    git worktree remove --force "$TMP_WT" >/dev/null 2>&1 || rm -rf "$TMP_WT"
}
trap cleanup EXIT

if git show-ref --verify --quiet "refs/heads/$BRANCH"; then
    git worktree add "$TMP_WT" "$BRANCH"
else
    git worktree add --orphan -b "$BRANCH" "$TMP_WT"
fi

find "$TMP_WT" -mindepth 1 -maxdepth 1 ! -name '.git' -exec rm -rf {} +
cp -a "$ROOT/site/." "$TMP_WT/"

(
    cd "$TMP_WT"
    git add -A
    if git diff --cached --quiet; then
        echo "No site/ changes to publish to $BRANCH."
    else
        git commit --no-verify -m "chore(pages): publish verified PRPL v1.0 site bundle"
        git push "$REMOTE" "$BRANCH"
        echo "Published verified site/ bundle to $REMOTE/$BRANCH."
    fi
)
