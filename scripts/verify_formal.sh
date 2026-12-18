#!/usr/bin/env bash
# Run all three formal verification suites from the repository root.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# Run the same Rust adapter against vendored Z3 and the installed or pinned cvc5.
adapter="$(cargo test --locked -p prpl-backend-smt --features external-cvc5 \
    --test arithmetic_queries --no-run --message-format=json | \
    jq -ers '[.[] | select(.target.name=="arithmetic_queries" and .executable!=null and (.features | index("external-cvc5"))) | .executable] | if length==1 then .[0] else error("Expected one solver test binary") end')"
test -x "$adapter"
"$adapter" --list --format terse | grep -Fx 'arithmetic_faults_are_in_the_standalone_query: test'
if command -v z3 >/dev/null && command -v cvc5 >/dev/null && command -v carcara >/dev/null; then
    "$adapter"
    python3 -B formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0
else
    toolchain_image="$(docker/toolchain-image)"
    docker image inspect "$toolchain_image" >/dev/null
    docker run --rm --network none --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" \
        -v "$adapter:/solver-check:ro" "$toolchain_image" /solver-check
    docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -v "$root:/workspace:ro" "$toolchain_image" \
        python3 -B /workspace/formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0
fi

python3 -B formal/ir-val/validate_refinement.py
python3 -B formal/quint/verify_quint.py
