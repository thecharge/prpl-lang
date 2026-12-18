#!/usr/bin/env bash
# PRPL unified local-first release orchestrator.
# Keeps origin/main, https://prpl.sndv.xyz/ (gh-pages), and GitHub Releases 100% in sync
# with zero silent skips and zero unverified artifacts.
set -euo pipefail

export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"
source "$ROOT/scripts/release_toolchain.sh"
check_release_compiler_environment
exec python3 -I -B "$ROOT/scripts/release_scope.py" "$@"
