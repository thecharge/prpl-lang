#!/usr/bin/env bash
# Idempotently install versioned PRPL git hooks.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

chmod +x .githooks/commit-msg .githooks/pre-commit .githooks/pre-push
git config core.hooksPath .githooks

echo "Installed git hooks from $(git config --get core.hooksPath)."
