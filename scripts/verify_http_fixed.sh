#!/usr/bin/env bash
# Check the actual C11 fixed-response code plus its arithmetic model.
set -euo pipefail
cd "$(dirname "$0")/.."
toolchain_image="$(docker/toolchain-image)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
bash scripts/run_c11_sanitizer.sh address,undefined "$work/test-runtime" \
  -Wconversion benchmarks/http_ping/test_runtime.c

python3 -B benchmarks/http_ping/test_identity.py
tool=()
if ! command -v cbmc >/dev/null || ! command -v z3 >/dev/null || ! command -v cvc5 >/dev/null; then
    tool=(docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" --network none --pull never -v "$PWD:/workspace:ro" -w /workspace "$toolchain_image")
fi
"${tool[@]}" python3 -B benchmarks/http_ping/verify_bounds.py
for check in write route; do
    bound=4
    if [[ "$check" == route ]]; then bound=20; fi
    "${tool[@]}" cbmc --bounds-check --pointer-check --signed-overflow-check \
        --unsigned-overflow-check --div-by-zero-check --unwinding-assertions \
        --unwind "$bound" "benchmarks/http_ping/check_$check.c" 2>&1 | tee "$work/$check.log"
    grep -q 'VERIFICATION SUCCESSFUL' "$work/$check.log"
    if grep -q 'WARNING: no body for function' "$work/$check.log"; then exit 1; fi
done
