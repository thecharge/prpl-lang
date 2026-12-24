#!/usr/bin/env bash
# Keep the repaired package and data handling contracts in local review and delivery.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${PRPL_BIN:?pass the candidate through PRPL_BIN}"
export PRPL_NO_CACHE=1
compiler="$(sha256sum "$PRPL_BIN")"
export PRPL_COMPILER_SHA256="${PRPL_COMPILER_SHA256:-${compiler%% *}}"
python3 -B tests/hooks/test_policy_review.py
python3 -B tests/hooks/test_package_policy.py "$PRPL_BIN"
cargo test --locked -p prpl-pkg --test workspace_snapshot
cargo test --locked -p prpl-wasm-web --lib project::virtual_packages
cargo test --locked -p prpl-lsp --test package_policy
cargo test --locked -p prpl-check --test taint_flow --test security_contracts
python3 -B tests/hooks/test_log_redaction.py
python3 -B tests/hooks/test_reduction_inputs.py
printf '%s\n' "$compiler" | sha256sum --check -
