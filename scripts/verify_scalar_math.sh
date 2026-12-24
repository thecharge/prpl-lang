#!/usr/bin/env bash
# Compare the checked-in MPFR corpus with both native optimization modes.
set -euo pipefail
cd "$(dirname "$0")/.."
export PRPL_NO_CACHE=1
uv run --no-project --with gmpy2==2.2.1 python -B tests/language/math/oracle.py
cargo test --locked -q -p prpl-vm --lib scalar_math_reference
python3 -B tests/hooks/test_scalar_math.py "$1" -v
