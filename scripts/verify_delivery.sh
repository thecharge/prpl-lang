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
    compat_options=(--preview)
    source "$ROOT/scripts/build_release_cli.sh"
    build_clean_release "$ROOT/target/repro_release_1"
    cp target/repro_release_1/release/prpl "$work/prpl"
    "$work/prpl" build --level 3 examples/prpl_jq/main.prpl -o "$work/prpl-jq"
    "$work/prpl" build --level 3 benchmarks/grep_rg/prpl_grep.prpl -o "$work/prpl-grep"
    candidate="$work/prpl"
else
    compat_options=()
    candidate="$(realpath "$1")"
fi
sha256sum "$candidate"
command -v vale >/dev/null
openspec validate deliver-prpl-beta --strict
"$candidate" doc --readme --check docs/readme_doc_test.prpl
"$candidate" doc --check docs/books_doc_test.prpl
python3 scripts/check_docs_standards.py
python3 scripts/build_pages.py --check-drift
clang-format --dry-run --Werror crates/prpl-backend-c11/c_src/{http_fixed,typed_data}.c benchmarks/http_ping/*.c
python3 scripts/check_prose.py docs/dev/*.md docs/guidelines/*.md benchmarks/http_ping/REVIEW.md
python3 -B tests/hooks/test_delivery.py
python3 -B scripts/verify_compatibility.py "$candidate" "${compat_options[@]}"
PRPL_BIN="$candidate" python3 -B scripts/run_conformance.py --differential
PRPL_BIN="$candidate" scripts/verify_examples.sh
python3 -B scripts/verify_alpha4.py "$candidate"
bash scripts/verify_http_fixed.sh
PRPL_BIN="$candidate" python3 -B tests/security/run_stride_suite.py

# Rebuild the recorded executables and run every trial again, including the cap.
review="target/delivery/http-${work##*/}-first.json"
repeat="target/delivery/http-${work##*/}-repeat.json"
for receipt in "$review" "$repeat"; do
    python3 -B benchmarks/http_ping/run.py --prpl "$candidate" --compiler-source "$ROOT"
    cp target/http-ping/report.json "$receipt"
done
python3 -B benchmarks/http_ping/verify_report.py "$review" --compiler-source "$ROOT" --prpl "$candidate" --repeat "$repeat"

# Run after timing. Coverage builds must never supply the release binaries.
scripts/verify_core_coverage.sh
(cd web && npm run mutate)
node --test web/test_web.mjs
node web/test_http_ping.mjs
cargo test --locked -p prpl-lsp --test lsp_jsonrpc
node web/test_account_types.mjs
node web/test_typed_files.mjs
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
# Include the working tree when running a local preview before the review commit.
git diff --no-renames --no-ext-diff "$base" -- crates > "$work/changes.diff"
while IFS= read -r -d '' source; do
    git diff --no-index --no-ext-diff -- /dev/null "$source" >> "$work/changes.diff" || [[ $? == 1 ]]
done < <(git ls-files --others --exclude-standard -z -- ':(glob)crates/*/src/**/*.rs')
if grep -E '^\+\+\+ b/crates/.*/src/.*\.rs$' "$work/changes.diff" >/dev/null; then
    command -v cargo-mutants >/dev/null
    bash scripts/verify_rust_mutations.sh "$work" "$ROOT/target/delivery/${work##*/}-rust"
fi
