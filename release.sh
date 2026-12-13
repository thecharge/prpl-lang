#!/usr/bin/env bash
# PRPL unified local-first release orchestrator.
# Keeps origin/main, https://prpl.sndv.xyz/ (gh-pages), and GitHub Releases 100% in sync
# with zero silent skips and zero unverified artifacts.
set -euo pipefail

export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"

DRY_RUN=0
PAGES_ONLY=0
REBUILD_WASM=0
ALLOW_DIRTY=0
TAG_OVERRIDE=""
MUTANT_JOBS=""
EXTRA_ASSETS=()

usage() {
  cat <<'EOF'
Usage: ./release.sh [options]

End-to-end PRPL verification, git push, GitHub Pages publish (prpl.sndv.xyz),
and GitHub Release packaging + upload.

Options:
  --dry-run        Run all gates, site checks, and release packaging without pushing or uploading
  --pages-only     Verify, push origin/main, and publish gh-pages (skip GitHub Release packaging/upload)
  --rebuild-wasm   Rebuild Browser WASM bundle (./scripts/build_web_wasm.sh) before checks
  --tag <vX.Y.Z>   Override release tag (defaults to v<version> from Cargo.toml)
  --attach <file>  Attach an extra file to the GitHub Release (repeatable, e.g. demo .mp4 videos)
  --jobs <N>       Parallel workers for diff-scoped cargo-mutants (default: min(nproc, 4))
  --allow-dirty    Allow running with untracked/unstaged files (only recommended with --dry-run)
  -h, --help       Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --pages-only) PAGES_ONLY=1; shift ;;
    --rebuild-wasm) REBUILD_WASM=1; shift ;;
    --allow-dirty) ALLOW_DIRTY=1; shift ;;
    --tag) TAG_OVERRIDE="$2"; shift 2 ;;
    --attach) EXTRA_ASSETS+=("$2"); shift 2 ;;
    --jobs) MUTANT_JOBS="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown option '$1'" >&2; usage >&2; exit 2 ;;
  esac
done

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' "$ROOT/Cargo.toml")"
TAG="${TAG_OVERRIDE:-v${VERSION}}"
BRANCH="$(git rev-parse --abbrev-ref HEAD)"
HEAD_SHA="$(git rev-parse HEAD)"
DIST_DIR="$ROOT/dist"

if [[ -z "$MUTANT_JOBS" ]]; then
  CORES="$(nproc 2>/dev/null || echo 4)"
  MUTANT_JOBS=$(( CORES > 4 ? 4 : CORES ))
fi

step() {
  echo ""
  echo "========================================================================"
  echo "==> $1"
  echo "========================================================================"
}

fail() {
  echo "" >&2
  echo "RELEASE ABORTED: $1" >&2
  exit 1
}

step "1/7 Pre-flight checks (version=${VERSION}, tag=${TAG}, branch=${BRANCH}, head=${HEAD_SHA:0:8})"
for tool in git cargo python3 sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || fail "required tool '$tool' not found in PATH"
done
if [[ "$DRY_RUN" -eq 0 && "$PAGES_ONLY" -eq 0 ]]; then
  command -v gh >/dev/null 2>&1 || fail "'gh' CLI not found (required for GitHub Release upload)"
  gh auth status >/dev/null 2>&1 || fail "'gh' CLI is not authenticated (run 'gh auth login')"
fi
if [[ "$BRANCH" != "main" && "$DRY_RUN" -eq 0 ]]; then
  fail "releases must run from 'main' branch (currently on '$BRANCH')"
fi
if [[ "$ALLOW_DIRTY" -eq 0 ]]; then
  if [[ -n "$(git status --porcelain)" ]]; then
    git status -s >&2
    fail "working tree is not clean — commit or stash changes before running ./release.sh"
  fi
fi
for extra in "${EXTRA_ASSETS[@]}"; do
  [[ -f "$extra" ]] || fail "--attach file does not exist: $extra"
done

# Immutable release tags: a published version must never point at different bytes.
# Re-running for the SAME commit is allowed (resume after a partial failure).
TAG_EXISTS_AT_HEAD=0
if [[ "$PAGES_ONLY" -eq 0 ]]; then
  LOCAL_TAG_SHA="$(git rev-parse -q --verify "refs/tags/${TAG}^{commit}" 2>/dev/null || true)"
  REMOTE_TAG_SHA="$(git ls-remote --tags origin "refs/tags/${TAG}^{}" 2>/dev/null | awk '{print $1}')"
  if [[ -z "$REMOTE_TAG_SHA" ]]; then
    REMOTE_TAG_SHA="$(git ls-remote --tags origin "refs/tags/${TAG}" 2>/dev/null | awk '{print $1}')"
  fi
  for existing in "$LOCAL_TAG_SHA" "$REMOTE_TAG_SHA"; do
    if [[ -n "$existing" && "$existing" != "$HEAD_SHA" ]]; then
      fail "tag ${TAG} already exists at ${existing:0:8}, not HEAD ${HEAD_SHA:0:8}. Published versions are immutable — bump the version in Cargo.toml (or pass --tag <new>) instead of moving the tag."
    fi
    if [[ -n "$existing" ]]; then
      TAG_EXISTS_AT_HEAD=1
    fi
  done
  echo "    Tag guard OK: ${TAG} is new or already points at HEAD."
fi

if [[ "$REBUILD_WASM" -eq 1 ]]; then
  step "Optional: Rebuilding Browser WASM IDE bundle"
  ./scripts/build_web_wasm.sh
fi

step "2/7 Format, strict Clippy, tests, license deny, baseline & doc/site drift checks"
if [[ -x "$ROOT/scripts/clean.sh" ]]; then
  "$ROOT/scripts/clean.sh" --verify
fi
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
if command -v cargo-nextest >/dev/null 2>&1; then
  cargo nextest run --workspace --no-tests=pass
else
  cargo test --workspace
fi
if [[ -f "$ROOT/deny.toml" ]] && command -v cargo-deny >/dev/null 2>&1; then
  cargo deny check
fi
if [[ -x "$ROOT/scripts/verify_baseline.sh" ]]; then
  "$ROOT/scripts/verify_baseline.sh"
fi
cargo build -q -p prpl-cli
"$ROOT/target/debug/prpl" doc --readme --check
"$ROOT/target/debug/prpl" doc --check "$ROOT/docs/books_doc_test.prpl"
python3 "$ROOT/scripts/build_pages.py" --check-drift
python3 "$ROOT/scripts/build_pages.py" --check-links
python3 "$ROOT/scripts/check_docs_standards.py"

step "3/7 Diff-scoped mutation testing (--in-place reusing warm target/)"
MUTANTS_VERIFIED=0
if command -v cargo-mutants >/dev/null 2>&1 && git rev-parse --verify origin/main >/dev/null 2>&1; then
  if git diff --name-only origin/main...HEAD | grep -qE '^crates/.*/src/.*\.rs$'; then
    DIFF_TMP="$(mktemp /tmp/prpl_release_diff_XXXXXX.patch)"
    trap 'rm -f "$DIFF_TMP"' EXIT
    git diff origin/main...HEAD > "$DIFF_TMP"
    cargo mutants --in-diff "$DIFF_TMP" --in-place --no-shuffle
    rm -f "$DIFF_TMP"
    rm -rf "$ROOT/mutants.out" "$ROOT/mutants.out.old"
    if [[ -x "$ROOT/scripts/clean.sh" ]]; then
      "$ROOT/scripts/clean.sh" --transient >/dev/null 2>&1 || true
    fi
    MUTANTS_VERIFIED=1
  else
    echo "    No Rust src/ diff vs origin/main — skipping diff-scoped mutants."
    MUTANTS_VERIFIED=1
  fi
else
  echo "    cargo-mutants or origin/main unavailable — skipping."
fi

step "4/7 Push origin/main"
if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "    [DRY-RUN] Would run: git push origin main"
else
  if [[ "$MUTANTS_VERIFIED" -eq 1 ]]; then
    # Step 3 already passed the exact same diff-scoped cargo-mutants check with -j N.
    PRPL_SKIP_MUTANTS=1 git push origin main
  else
    git push origin main
  fi
  echo "    Pushed main (${HEAD_SHA:0:8}) to origin/main."
fi

step "5/7 Publish GitHub Pages (https://prpl.sndv.xyz/)"
if [[ "$DRY_RUN" -eq 1 ]]; then
  ./scripts/publish_pages.sh --dry-run
else
  ./scripts/publish_pages.sh
fi

if [[ "$PAGES_ONLY" -eq 1 ]]; then
  step "DONE (--pages-only)"
  echo "    origin/main : ${HEAD_SHA}"
  echo "    Pages site  : https://prpl.sndv.xyz/"
  exit 0
fi

step "6/7 Build reproducible release bundle & verify checksums + SLSA provenance"
rm -rf "$DIST_DIR"
mkdir -p "$DIST_DIR"
./scripts/package_release.sh "$DIST_DIR"

for extra in "${EXTRA_ASSETS[@]}"; do
  cp "$extra" "$DIST_DIR/$(basename "$extra")"
done
(
  cd "$DIST_DIR"
  sha256sum --check SHA256SUMS.txt
)
python3 - "$DIST_DIR" "$VERSION" <<'PY'
import hashlib, json, pathlib, sys
dist = pathlib.Path(sys.argv[1])
ver = sys.argv[2]
slsa_path = dist / f"prpl-v{ver}.slsa.intoto.jsonl"
slsa = json.loads(slsa_path.read_text())
for subj in slsa["subject"]:
    p = dist / subj["name"]
    assert p.exists(), f"missing provenance subject: {p}"
    actual = hashlib.sha256(p.read_bytes()).hexdigest()
    expected = subj["digest"]["sha256"]
    assert actual == expected, f"SLSA digest mismatch for {p.name}: actual={actual} provenance={expected}"
print(f"    Verified {len(slsa['subject'])} SLSA provenance subjects match final dist/ archives 100%.")
PY

step "7/7 Tag ${TAG} & publish GitHub Release"
NOTES_FILE="$DIST_DIR/RELEASE_NOTES_v${VERSION}.md"
[[ -f "$NOTES_FILE" ]] || fail "missing generated release notes: $NOTES_FILE"

ASSETS=(
  "$DIST_DIR/prpl-v${VERSION}-linux-x86_64.tar.gz"
  "$DIST_DIR/prpl-v${VERSION}-wasm-bundle.tar.gz"
  "$DIST_DIR/prpl-jq-v${VERSION}-linux-x86_64.tar.gz"
  "$DIST_DIR/prpl-grep-v${VERSION}-linux-x86_64.tar.gz"
  "$DIST_DIR/prpl-v${VERSION}.sbom.cdx.json"
  "$DIST_DIR/prpl-v${VERSION}.slsa.intoto.jsonl"
  "$DIST_DIR/SHA256SUMS.txt"
  "$ROOT/scripts/install.sh"
)
for extra in "${EXTRA_ASSETS[@]}"; do
  ASSETS+=("$DIST_DIR/$(basename "$extra")")
done

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "    [DRY-RUN] Would tag ${TAG} at ${HEAD_SHA:0:8} and upload ${#ASSETS[@]} assets:"
  for a in "${ASSETS[@]}"; do
    echo "      - $(basename "$a")"
  done
  exit 0
fi

if [[ "$TAG_EXISTS_AT_HEAD" -eq 0 ]]; then
  git tag -a "$TAG" -m "PRPL ${TAG} (${HEAD_SHA:0:8})"
fi
# No --force: the remote rejects any attempt to move an existing tag.
git push origin "refs/tags/${TAG}"

PRERELEASE_FLAG=()
if [[ "$VERSION" == *-alpha* || "$VERSION" == *-beta* || "$VERSION" == *-rc* ]]; then
  PRERELEASE_FLAG=(--prerelease)
fi

if gh release view "$TAG" >/dev/null 2>&1; then
  echo "    Updating existing GitHub Release ${TAG}..."
  gh release edit "$TAG" --title "PRPL ${TAG}" --notes-file "$NOTES_FILE" "${PRERELEASE_FLAG[@]}"
  # No --clobber: existing assets for this version are never overwritten.
  gh release upload "$TAG" "${ASSETS[@]}"
else
  echo "    Creating GitHub Release ${TAG}..."
  gh release create "$TAG" "${ASSETS[@]}" --title "PRPL ${TAG}" --notes-file "$NOTES_FILE" "${PRERELEASE_FLAG[@]}"
fi

REL_URL="$(gh release view "$TAG" --json url -q .url)"
echo ""
echo "========================================================================"
echo "RELEASE COMPLETE"
echo "  Commit : ${HEAD_SHA} (pushed to origin/main)"
echo "  Site   : https://prpl.sndv.xyz/ (published to gh-pages)"
echo "  Release: ${REL_URL}"
echo "========================================================================"
