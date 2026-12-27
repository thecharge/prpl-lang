#!/usr/bin/env bash
# PRPL unified local-first release orchestrator.
# Keeps origin/main, https://prpl.sndv.xyz/ (gh-pages), and GitHub Releases 100% in sync
# with zero silent skips and zero unverified artifacts.
set -euo pipefail

export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source "$ROOT/scripts/release_toolchain.sh"
check_release_compiler_environment
source "$ROOT/scripts/release_tags.sh"

# Keep passing inline snapshots from appending run IDs to tracked pending files.
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"

release_work=""
DRY_RUN=0
ALLOW_PAGES_WORKTREE=0
PAGES_ONLY=0
REBUILD_WASM=0
REUSE_REHEARSAL=0
ALLOW_DIRTY=0
TAG_OVERRIDE=""
MUTANT_JOBS=auto
EXCLUDE_TESTS="${PRPL_EXCLUDE_TESTS:-}"
BENCH_MODE="${PRPL_BENCH_MODE:-all}"
EXTRA_ASSETS=()

usage() {
  cat <<'EOF'
Usage: ./release.sh [options]

End-to-end PRPL verification, git push, GitHub Pages publish (prpl.sndv.xyz),
and GitHub Release packaging + upload.

Options:
  --dry-run        Run all gates, site checks, and release packaging without pushing or uploading
  --reuse-rehearsal  Validate and reuse the exact distribution from a successful full rehearsal
  --allow-pages-worktree  Permit a temporary GitHub Pages worktree for this publication
  --pages-only     Verify, push origin/main, and publish gh-pages (skip GitHub Release packaging/upload)
  --rebuild-wasm   Rebuild Browser WASM bundle (./scripts/build_web_wasm.sh) before checks
  --tag <vX.Y.Z>   Confirm release tag (must match v<version> from Cargo.toml)
  --attach <file>  Attach an extra file to the GitHub Release (repeatable, e.g. demo .mp4 videos)
  --jobs <N>       Worker count for hook tests. Run mutation_qualification.py qualify --jobs N separately.
  --exclude-tests <csv>  Transparently exclude named test suites (recorded in selection.json)
  --bench <mode>   Benchmark mode: all (default), none, or comma-separated suite names (e.g. http-ping)
  --allow-dirty    Allow running with untracked/unstaged files (only recommended with --dry-run)
  -h, --help       Show this help message
EOF
}

parse_filter_option() {
  case "$1" in
    --exclude-tests=*) EXCLUDE_TESTS="${1#*=}"; return 0 ;;
    --exclude-tests) EXCLUDE_TESTS="${2:?missing test suite list}"; return 2 ;;
    --bench=*) BENCH_MODE="${1#*=}"; return 0 ;;
    --bench) BENCH_MODE="${2:?missing bench mode}"; return 2 ;;
    *) return 1 ;;
  esac
}

parse_flag_option() {
  case "$1" in
    --reuse-rehearsal) REUSE_REHEARSAL=1 ;;
    --dry-run) DRY_RUN=1 ;;
    --allow-pages-worktree) ALLOW_PAGES_WORKTREE=1 ;;
    --pages-only) PAGES_ONLY=1 ;;
    --rebuild-wasm) REBUILD_WASM=1 ;;
    --allow-dirty) ALLOW_DIRTY=1 ;;
    *) return 1 ;;
  esac
}

parse_options() {
  while [[ $# -gt 0 ]]; do
    if parse_flag_option "$1"; then shift; continue; fi
    local rc=0
    parse_filter_option "$1" "${2:-}" || rc=$?
    if [[ "$rc" -eq 0 ]]; then shift; continue; fi
    if [[ "$rc" -eq 2 ]]; then shift 2; continue; fi
    case "$1" in
      --tag) TAG_OVERRIDE="$2"; shift 2 ;;
      --attach) EXTRA_ASSETS+=("$2"); shift 2 ;;
      --jobs) MUTANT_JOBS="${2:?missing job count}"; [[ "$MUTANT_JOBS" =~ ^[1-9][0-9]*$ ]] || { echo "Invalid worker count" >&2; exit 2; }; shift 2 ;;
      -h|--help) usage; exit 0 ;;
      *) echo "ERROR: unknown option '$1'" >&2; usage >&2; exit 2 ;;
    esac
  done
}

parse_options "$@"
validate_promotion() {
  if (( !DRY_RUN && !PAGES_ONLY && !REUSE_REHEARSAL )); then
    echo "Publication requires --reuse-rehearsal and a verified distribution." >&2
    exit 2
  fi
  if (( !DRY_RUN )) && [[ -n "$EXCLUDE_TESTS" || "$BENCH_MODE" != all ]]; then
    echo "Filtered checks cannot qualify a publication." >&2
    exit 2
  fi
}
export PRPL_STAGE_CACHE="${PRPL_STAGE_CACHE:-1}"
if [[ "$DRY_RUN" == 0 && "$ALLOW_PAGES_WORKTREE" != 1 ]]; then
  echo "GitHub Pages requires explicit permission for a temporary worktree (--allow-pages-worktree)." >&2
  exit 2
fi

validate_promotion
if [[ "$REUSE_REHEARSAL" == 1 ]] && (( DRY_RUN || PAGES_ONLY || REBUILD_WASM || ALLOW_DIRTY || ${#EXTRA_ASSETS[@]} )); then
  echo "Reuse requires a full publication with unchanged inputs and no attachments." >&2
  exit 2
fi

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' "$ROOT/Cargo.toml")"
TAG="${TAG_OVERRIDE:-v${VERSION}}"
BRANCH="$(git rev-parse --abbrev-ref HEAD)"
HEAD_SHA="$(git rev-parse HEAD)"
DIST_DIR="$ROOT/dist/$TAG"

if [[ "$MUTANT_JOBS" == auto ]]; then
  CORES="$(nproc 2>/dev/null || echo 4)"
  MUTANT_JOBS=$(( CORES > 4 ? 4 : CORES ))
fi

export CARGO_MUTANTS_JOBS="$MUTANT_JOBS"
export PRPL_EXCLUDE_TESTS="$EXCLUDE_TESTS"
export PRPL_BENCH_MODE="$BENCH_MODE"
mkdir -p "$ROOT/target/delivery"
evidence="${PRPL_RELEASE_EVIDENCE:?Run ./release.sh}"
python3 -c 'import json, os, sys; open(sys.argv[1], "w").write(json.dumps({"exclude_tests": [x for x in os.environ.get("PRPL_EXCLUDE_TESTS", "").split(",") if x.strip()], "bench_mode": os.environ.get("PRPL_BENCH_MODE", "all")}, indent=2) + "\n")' "$evidence/selection.json"
echo "Release stage results: $evidence/stages.json"

measure_stage() {
  local directories=("$ROOT/target/debug" "$ROOT/target/release" "$ROOT/target/wasm32-unknown-unknown")
  if [[ -n "${release_work:-}" ]]; then directories+=("$release_work"); fi
  python3 -B scripts/release_stages.py "$evidence/stages.json" "$HEAD_SHA" --owner "${PRPL_RELEASE_ID:-}" "$@" "${directories[@]}"
}

finish_run() {
  local result=$?
  measure_stage --exit "$result" || result=1
  if [[ -n "${release_work:-}" ]]; then rm -rf -- "$release_work" || result=1; fi
  exit "$result"
}
trap finish_run EXIT
trap 'exit 143' TERM
trap 'exit 130' INT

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

check_release_tools() {
  step "Pre-flight checks (version=${VERSION}, tag=${TAG}, branch=${BRANCH}, head=${HEAD_SHA:0:8})"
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
  [[ "$TAG" == "v$VERSION" ]] || fail "Tag must match the workspace version"
}

check_release_checkout() {
  if [[ "$DRY_RUN" -eq 0 ]]; then
    [[ "$ALLOW_DIRTY" -eq 0 ]] || fail "--allow-dirty is restricted to --dry-run"
    [[ "$(realpath "$(git config --get core.hooksPath)")" == "$ROOT/.githooks" && -x .githooks/pre-push ]] || fail "Install repository hooks before release"
    [[ "${PRPL_SKIP_MUTANTS:-0}" != 1 && -z "${PYTHONOPTIMIZE:-}" ]] || fail "Release checks must be enabled"
    ./scripts/check_push_policy.sh origin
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
}

check_candidate_sources() {
  if [[ "$REBUILD_WASM" -eq 1 ]]; then
    step "Optional: Rebuilding Browser WASM IDE bundle"
    ./scripts/build_web_wasm.sh
  fi

  if [[ "$PAGES_ONLY" -eq 0 ]]; then
    step "Check the candidate source before the full distribution gates"
    "$ROOT/scripts/clean.sh" --verify
    return
  fi
  step "Check sources and documentation for Pages"
  if [[ -x "$ROOT/scripts/clean.sh" ]]; then
    "$ROOT/scripts/clean.sh" --verify
  fi
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  if command -v cargo-nextest >/dev/null 2>&1; then
    cargo nextest run --workspace --no-tests=fail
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
  python3 -B scripts/verify_language_book.py "$ROOT/target/debug/prpl"
  python3 -B scripts/generate_web_bundle_data.py --check
  python3 -B tests/hooks/test_ide_examples.py "$ROOT/target/debug/prpl"
  python3 "$ROOT/scripts/build_pages.py" --check-drift
  python3 "$ROOT/scripts/build_pages.py" --check-links
  python3 "$ROOT/scripts/check_docs_standards.py"
}

reusable_dry_run() {
  [[ -z "$EXCLUDE_TESTS" && "$BENCH_MODE" == all ]] &&
    (( DRY_RUN && ! PAGES_ONLY && ! REBUILD_WASM && ! ALLOW_DIRTY && ${#EXTRA_ASSETS[@]} == 0 ))
}

verify_distribution() {
  step "Verify the complete release before publishing"
  if [[ "$PAGES_ONLY" -eq 0 ]]; then
    final_dist="$DIST_DIR"
    if [[ "$DRY_RUN" -eq 1 ]]; then
      final_dist="$ROOT/dist/rehearsals/$TAG/$HEAD_SHA"
    fi
    mkdir -p -- "$(dirname -- "$final_dist")"
    release_work="$(mktemp -d -- "$(dirname -- "$final_dist")/.release.XXXXXXXX")"
    DIST_DIR="$release_work/dist"
    push_base="$(git merge-base origin/main HEAD)"
    site_before="$(python3 -B scripts/site_verification.py)"
    if [[ "$REUSE_REHEARSAL" == 1 ]]; then
      python3 -B scripts/distribution_reuse.py reuse "$VERSION" --folder "$DIST_DIR" --compiler "$release_work/compiler.sha256"
      export PRPL_RELEASE_VERIFIED_VERSION="$VERSION"
    else
      if reusable_dry_run; then
        python3 -B scripts/distribution_reuse.py start "$VERSION" --folder "$evidence"
      fi
      ./scripts/verify_release.sh "$DIST_DIR" "$release_work/compiler.sha256"
    fi
    compiler_sha256="$(cat "$release_work/compiler.sha256")"
  fi
}

push_verified_main() {
  step "Push origin/main with all hooks"
  if [[ "$DRY_RUN" -eq 1 ]]; then
    if [[ "$PAGES_ONLY" -eq 1 ]]; then
      python3 -B scripts/mutation_qualification.py verify
    else
      [[ -z "$(git status --porcelain)" && "$(git rev-parse HEAD)" == "$HEAD_SHA" ]] || fail "Candidate changed"
      [[ "$(git merge-base origin/main HEAD)" == "$push_base" ]] || fail "Push scope changed"
      echo "    [DRY-RUN] Verified the full release mutation qualification during packaging"
    fi
  else
    [[ -z "$(git status --porcelain)" && "$(git rev-parse HEAD)" == "$HEAD_SHA" ]] || fail "Candidate changed"
    command -v cargo-mutants >/dev/null || fail "Missing mutation tester"
    ./scripts/check_push_policy.sh origin
    if [[ "$(git ls-remote origin refs/heads/main | cut -f1)" == "$HEAD_SHA" ]]; then
      echo "    origin/main already points to ${HEAD_SHA:0:8}; skipping redundant push"
    else
      git push origin main
    fi
    [[ "$(git ls-remote origin refs/heads/main | cut -f1)" == "$HEAD_SHA" ]] || fail "Main SHA mismatch"
  fi
}

publish_verified_site() {
  step "Publish GitHub Pages (https://prpl.sndv.xyz/)"
  if [[ "$DRY_RUN" -eq 1 ]]; then
    if [[ "$PAGES_ONLY" == 0 && "$site_before" == "$(python3 -B scripts/site_verification.py)" ]]; then
      echo "    [DRY-RUN] Reused verified Pages inputs from the distribution checks"
    else
      ./scripts/publish_pages.sh --dry-run
    fi
  else
    ./scripts/publish_pages.sh --allow-pages-worktree
    python3 -B scripts/verify_live_pages.py "$evidence/live-pages.json"
  fi

  if [[ "$PAGES_ONLY" -eq 1 ]]; then
    step "DONE (--pages-only)"
    echo "    origin/main : ${HEAD_SHA}"
    echo "    Pages site  : https://prpl.sndv.xyz/"
    return 0
  fi
}

check_asset_inventory() {
  step "Recheck final checksums and source provenance"
  python3 scripts/verify_release_assets.py "$DIST_DIR" "$VERSION" --compiler-sha256 "$compiler_sha256"
  for extra in "${EXTRA_ASSETS[@]}"; do
    name="$(basename "$extra")"
    [[ "$name" =~ ^[[:alnum:]_.-]+$ && ! -e "$DIST_DIR/$name" ]] || fail "Asset collision or invalid name: $name"
    cp "$extra" "$DIST_DIR/$name"
    (cd "$DIST_DIR" && sha256sum -- "$name" >> SHA256SUMS.txt)
  done
  (cd "$DIST_DIR" && sha256sum --check SHA256SUMS.txt)
  python3 -B scripts/release_publication.py retain "$DIST_DIR" "$final_dist"
  DIST_DIR="$final_dist"
  if reusable_dry_run; then
    python3 -B scripts/distribution_reuse.py record "$VERSION" --folder "$evidence" --compiler "$release_work/compiler.sha256"
  fi
}

prepare_release_assets() {
  step "Tag ${TAG} & publish GitHub Release"
  NOTES_FILE="$DIST_DIR/RELEASE_NOTES_v${VERSION}.md"
  [[ -f "$NOTES_FILE" ]] || fail "missing generated release notes: $NOTES_FILE"

  ASSETS=(
    "$DIST_DIR/prpl-v${VERSION}-linux-x86_64.tar.gz"
    "$DIST_DIR/prpl-v${VERSION}-wasm-bundle.tar.gz"
    "$DIST_DIR/prpl-task-v${VERSION}-linux-x86_64.tar.gz"
    "$DIST_DIR/prpl-jq-v${VERSION}-linux-x86_64.tar.gz"
    "$DIST_DIR/prpl-grep-v${VERSION}-linux-x86_64.tar.gz"
    "$DIST_DIR/prpl-v${VERSION}.sbom.cdx.json"
    "$DIST_DIR/prpl-v${VERSION}.slsa.intoto.jsonl"
    "$DIST_DIR/SHA256SUMS.txt"
    "$DIST_DIR/install.sh"
    "$NOTES_FILE"
  )
  for extra in "${EXTRA_ASSETS[@]}"; do
    ASSETS+=("$DIST_DIR/$(basename "$extra")")
  done

  if [[ "$DRY_RUN" -eq 1 ]]; then
    echo "    [DRY-RUN] Would tag ${TAG} at ${HEAD_SHA:0:8} and upload ${#ASSETS[@]} assets:"
    for a in "${ASSETS[@]}"; do
      echo "      - $(basename "$a")"
    done
    return 0
  fi
}

upload_release() {
  python3 -B scripts/release_publication.py publish "$DIST_DIR" "$TAG" "$NOTES_FILE"
  REL_URL="$(gh release view "$TAG" --json url -q .url)"
}

report_release() {
  echo ""
  echo "========================================================================"
  echo "RELEASE COMPLETE"
  echo "  Commit : ${HEAD_SHA} (pushed to origin/main)"
  echo "  Site   : https://prpl.sndv.xyz/ (published to gh-pages)"
  echo "  Release: ${REL_URL}"
  echo "========================================================================"
}

run_preflight() {
  touch "$evidence/containers"
  if [[ "$PAGES_ONLY" == 0 && -z "$EXCLUDE_TESTS" && "$BENCH_MODE" == all ]]; then
    # Direct rehearsals and promotions must enforce the same checks as prpl-task.
    # The doctor also verifies the signed toolchain image.
    python3 -B scripts/release_prerequisites.py
  else
    python3 -B scripts/toolchain_cache.py verify
  fi
  check_release_tools
  check_release_checkout
  check_tag_identity
  python3 -B scripts/native_dependency.py verify
  python3 -B scripts/mutation_qualification.py verify
}

run_sources() { check_candidate_sources; }
run_distribution() { verify_distribution; }
run_inventory() { check_asset_inventory; }
run_push() { push_verified_main; }
run_pages() { publish_verified_site; }
run_publish() {
  prepare_release_assets
  if (( !DRY_RUN )); then
    push_verified_tag
    upload_release
  fi
}

execute_release() {
  local plan stage
  local -a options stages
  options=()
  if (( !DRY_RUN && !PAGES_ONLY )); then options+=(--live); fi
  # Check ownership and complexity before invoking the bootstrap compiler or probing the host.
  tooling/standards/run.sh tooling/standards/check.py
  tooling/standards/run.sh tooling/standards/complexity.py
  plan="$(python3 -B scripts/release_graph.py run "${options[@]}")"
  mapfile -t stages <<<"$plan"
  for stage in "${stages[@]}"; do
    declare -F "${stage/./_}" >/dev/null || fail "Missing release handler for $stage"
  done
  for stage in "${stages[@]}"; do
    if (( PAGES_ONLY )); then
      case "$stage" in run.distribution|run.inventory|run.publish) continue ;; esac
    fi
    measure_stage --stage "$stage"
    "${stage/./_}"
  done
  if (( !DRY_RUN && !PAGES_ONLY )); then report_release; fi
}

execute_release
