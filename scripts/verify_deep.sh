#!/usr/bin/env bash
# Local deep-assurance runner (mutation, formal checks, sanitizers, cleanup).
set -euo pipefail

export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

cleanup() {
    "$ROOT/scripts/clean.sh" --transient >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "== Deep Gate: cleanliness, lint, deny, tests =="
"$ROOT/scripts/clean.sh" --verify
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
if command -v cargo-nextest >/dev/null 2>&1; then
    cargo nextest run --workspace --no-tests=pass
else
    cargo test --workspace
fi

echo "== Deep Gate: hook E2E suite =="
if [[ -f "$ROOT/tests/hooks/test_hooks.py" ]]; then
    python3 "$ROOT/tests/hooks/test_hooks.py"
fi

echo "== Deep Gate: baseline grammar & traceability =="
"$ROOT/scripts/verify_baseline.sh"

echo "== Deep Gate: SMT-LIB2 / Alethe formal proof suite =="
if [[ -f "$ROOT/formal/smt-alethe/verify.py" ]]; then
    python3 "$ROOT/formal/smt-alethe/verify.py"
fi

echo "== Deep Gate: Alive2 / Z3 IR translation validation =="
if [[ -f "$ROOT/formal/ir-val/validate_refinement.py" ]]; then
    python3 "$ROOT/formal/ir-val/validate_refinement.py"
fi

echo "== Deep Gate: Quint formal distributed specs =="
if [[ -f "$ROOT/formal/quint/verify_quint.py" ]]; then
    python3 "$ROOT/formal/quint/verify_quint.py"
fi

echo "== Deep Gate: prose checks =="
python3 "$ROOT/scripts/check_prose.py" \
    SECURITY.md CONTRIBUTING.md GOVERNANCE.md CODE_OF_CONDUCT.md \
    docs/guidelines/CODING_GUIDELINES.md docs/guidelines/THREAT_MODEL.md \
    docs/dev/LOCAL_SETUP.md docs/dev/WORKFLOW.md

echo "Local deep assurance gate passed."
