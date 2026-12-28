#!/usr/bin/env bash
# Local-first static site publisher for https://prpl.sndv.xyz (`site/`).
# Supports two zero-CI deployment targets (GitHub Actions stays disabled):
#   1. Cloudflare Pages: `./scripts/publish_pages.sh --cloudflare`
#   2. GitHub Pages:     `./scripts/publish_pages.sh` (`site/` -> `gh-pages` branch)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DRY_RUN=0
ALLOW_PAGES_WORKTREE=0
TARGET="gh-pages"
REMOTE="origin"
BRANCH="gh-pages"
CF_PROJECT="${PRPL_CF_PAGES_PROJECT:-prpl-lang}"

parse_options() {
  while [[ $# -gt 0 ]]; do
      case "$1" in
          --dry-run) DRY_RUN=1; shift ;;
          --allow-pages-worktree) ALLOW_PAGES_WORKTREE=1; shift ;;
          --cloudflare) TARGET="cloudflare"; shift ;;
          --project) CF_PROJECT="$2"; shift 2 ;;
          --remote) REMOTE="$2"; shift 2 ;;
          --branch) BRANCH="$2"; shift 2 ;;
          -h|--help)
              echo "Usage: $0 [--dry-run] [--allow-pages-worktree] [--cloudflare [--project prpl-lang]] [--remote origin] [--branch gh-pages]"
              exit 0
              ;;
          *)
              echo "Unknown option: $1" >&2
              exit 2
              ;;
      esac
  done
}

parse_options "$@"
if [[ "$DRY_RUN" == 0 && "$TARGET" == gh-pages && "$ALLOW_PAGES_WORKTREE" != 1 ]]; then
    echo "GitHub Pages requires explicit permission for a temporary worktree (--allow-pages-worktree)." >&2
    exit 2
fi

verify_site_bundle() {
    echo "==> Checking the committed site/ bundle for https://prpl.sndv.xyz"
    local cli="${PRPL_BIN:-$ROOT/target/release/prpl}"
    [[ -x "$cli" ]] || cli="$ROOT/target/debug/prpl"
    test -x "$cli" || { echo "Missing required PRPL CLI binary: $cli" >&2; exit 1; }
    "$cli" graph gates
    test -e "$ROOT/site/.nojekyll" || { echo "Missing required site artifact: site/.nojekyll" >&2; exit 1; }
    for required in CNAME _headers robots.txt sitemap.xml index.html benchmarks.html ide/index.html; do
        test -s "$ROOT/site/$required" || { echo "Missing required site artifact: site/$required" >&2; exit 1; }
    done
    grep -Fx "prpl.sndv.xyz" "$ROOT/site/CNAME" >/dev/null || { echo "Unexpected CNAME in site/CNAME" >&2; exit 1; }
}

verify_site_bundle

if [[ "$DRY_RUN" -eq 1 ]]; then
    FILE_COUNT="$(find "$ROOT/site" -type f | wc -l)"
    echo "DRY RUN OK: verified $FILE_COUNT files in site/ ready for https://prpl.sndv.xyz (target=$TARGET)."
    exit 0
fi

if [[ "$TARGET" == "cloudflare" ]]; then
    WRANGLER_BIN=""
    if command -v wrangler >/dev/null 2>&1; then
        WRANGLER_BIN="wrangler"
    elif [[ -x "$ROOT/../sndv.xyz/node_modules/.bin/wrangler" ]]; then
        WRANGLER_BIN="$ROOT/../sndv.xyz/node_modules/.bin/wrangler"
    else
        echo "ERROR: wrangler not found in PATH or ../sndv.xyz/node_modules/.bin/wrangler" >&2
        exit 1
    fi
    "$WRANGLER_BIN" pages deploy "$ROOT/site" --project-name "$CF_PROJECT" --branch main
    echo "Deployed site/ to Cloudflare Pages project '$CF_PROJECT' (attach custom domain prpl.sndv.xyz)."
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
    # gh-pages contains only static files. Run the same verified hooks from the source checkout.
    export GITLEAKS_CONFIG="$ROOT/.gitleaks.toml"
    git add -A
    test "$(git write-tree)" = "$(git -C "$ROOT" rev-parse HEAD:site)" || {
        echo "Pages content differs from committed site/" >&2
        exit 1
    }
    if git diff --cached --quiet; then
        echo "No site/ changes to publish to $BRANCH."
    else
        git -c core.hooksPath="$ROOT/.githooks" commit -m "chore(pages): publish verified PRPL v1.0 site bundle for prpl.sndv.xyz"
    fi
    "$ROOT/scripts/check_push_policy.sh" "$REMOTE"
    git -c core.hooksPath="$ROOT/.githooks" push "$REMOTE" "$BRANCH"
    test "$(git ls-remote "$REMOTE" "refs/heads/$BRANCH" | cut -f1)" = "$(git rev-parse HEAD)"
    echo "Verified site/ on $REMOTE/$BRANCH (CNAME=prpl.sndv.xyz)."
)
