#!/usr/bin/env bash
# Check the actual C11 fixed-response code plus its arithmetic model.
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
gcc -std=c11 -O1 -Wall -Wextra -Werror -Wconversion -fsanitize=address,undefined \
  -pthread benchmarks/http_ping/test_runtime.c -o "$work/test-runtime"
"$work/test-runtime"

tool=()
if ! command -v cbmc >/dev/null || ! command -v z3 >/dev/null || ! command -v cvc5 >/dev/null; then
    tool=(docker run --rm --network none --pull never -v "$PWD:/workspace:ro" -w /workspace prpl-ci-toolchain:local)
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
