#!/usr/bin/env bash
# One fail-closed chain for the pre-push hook and extracted release archives.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
mkdir -p target/delivery
work="$(mktemp -d "$ROOT/target/delivery/run.XXXXXXXX")"
trap 'rm -rf "$work"' EXIT
[[ -z "${PYTHONOPTIMIZE:-}" ]] || { echo "Python assertions must be enabled." >&2; exit 1; }
export INSTA_PENDING_DIR="$ROOT/target/insta-pending"

if [[ $# == 0 ]]; then
    source "$ROOT/scripts/build_release_cli.sh"
    build_clean_release "$ROOT/target/repro_release_1"
    cp target/repro_release_1/release/prpl "$work/prpl"
    "$work/prpl" build --level 3 examples/prpl_jq/main.prpl -o "$work/prpl-jq"
    "$work/prpl" build --level 3 benchmarks/grep_rg/prpl_grep.prpl -o "$work/prpl-grep"
    candidate="$work/prpl"
else
    candidate="$(realpath "$1")"
fi
sha256sum "$candidate"
command -v vale >/dev/null
openspec validate deliver-prpl-beta --strict
"$candidate" doc --readme --check docs/readme_doc_test.prpl
"$candidate" doc --check docs/books_doc_test.prpl
python3 scripts/check_docs_standards.py
python3 scripts/build_pages.py --check-drift
clang-format --dry-run --Werror crates/prpl-backend-c11/c_src/http_fixed.c benchmarks/http_ping/*.c
python3 scripts/check_prose.py docs/dev/*.md docs/guidelines/*.md benchmarks/http_ping/REVIEW.md
python3 -B tests/hooks/test_delivery.py
python3 -B scripts/verify_compatibility.py "$candidate"
PRPL_BIN="$candidate" python3 -B scripts/run_conformance.py --differential
PRPL_BIN="$candidate" scripts/verify_examples.sh
bash scripts/verify_http_fixed.sh
PRPL_BIN="$candidate" python3 -B tests/security/run_stride_suite.py

# Rebuild the recorded executables and run every trial again, including the cap.
python3 -B benchmarks/http_ping/run.py --prpl "$candidate" --compiler-source "$ROOT"
repeat="target/delivery/http-${work##*/}.json"
cp target/http-ping/report.json "$repeat"
python3 -B benchmarks/http_ping/verify_report.py --compiler-source "$ROOT" --prpl "$candidate" --repeat "$repeat"

# Run after timing. Coverage builds must never supply the release binaries.
scripts/verify_core_coverage.sh
(cd web && npm run mutate)
node --test web/test_web.mjs
node web/test_http_ping.mjs
node web/test_portal.mjs
node web/e2e_playwright.mjs

# Test every changed Rust implementation. Release diffs must still cover the
# full increment when origin/main already points at the release commit.
if [[ $# == 0 ]]; then
    base="$(git merge-base origin/main HEAD)"
else
    base="$(python3 -B -c 'from scripts.verify_compatibility import BASE_COMMIT; print(BASE_COMMIT)')"
fi
git clang-format --diff "$base" HEAD -- crates/prpl-backend-c11/c_src/
git diff --no-renames --no-ext-diff "$base" HEAD -- crates > "$work/changes.diff"
if grep -E '^\+\+\+ b/crates/.*/src/.*\.rs$' "$work/changes.diff" >/dev/null; then
    command -v cargo-mutants >/dev/null
    # CLI regression tests must exercise the mutated code, never the archive.
    env -u PRPL_BIN cargo mutants --in-diff "$work/changes.diff" --in-place \
        --output "$ROOT/target/delivery/${work##*/}-rust"
fi
