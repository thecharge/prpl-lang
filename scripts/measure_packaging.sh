#!/usr/bin/env bash
# Measure exactly distribution stage two without entering the release orchestrator.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source scripts/release_toolchain.sh
check_release_compiler_environment
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
source scripts/delivery_evidence.sh
revision="$(delivery_revision)"
VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
WORK="$(mktemp -d)"
trap 'rm -rf -- "$WORK"' EXIT
OUT_DIR="$WORK/dist"
start="$(python3 -B -c 'import time; print(time.monotonic())')"
source scripts/package_stage.sh
[[ "$(delivery_revision)" == "$revision" ]]
python3 -B - "$start" "$revision" "$compiler_sha256" <<'PY'
import json
from pathlib import Path
import sys
import time
elapsed = time.monotonic() - float(sys.argv[1])
reference = 826.238167216
report = dict(commit=sys.argv[2], sha256=sys.argv[3], elapsed_seconds=elapsed,
              reference_seconds=reference, improvement=1 - elapsed / reference)
print(json.dumps(report))
path = Path("target/delivery") / ("packaging-" + sys.argv[2] + ".json")
path.parent.mkdir(parents=True, exist_ok=True)
path.write_text(json.dumps(report, indent=2) + "\n")
if elapsed > reference * 0.6:
    raise SystemExit("Packaging did not improve by 40 percent")
PY
