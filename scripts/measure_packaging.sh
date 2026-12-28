#!/usr/bin/env bash
# Measure the packaging stage alone without entering the release orchestrator.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source scripts/release_toolchain.sh
check_release_compiler_environment
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
source scripts/delivery_evidence.sh
revision="$(delivery_revision)"
VERSION="$(tr -d ' \t\r\n' < VERSION)"
WORK="$(mktemp -d)"
trap 'rm -rf -- "$WORK"' EXIT
OUT_DIR="$WORK/dist"
source scripts/package_stage.sh
