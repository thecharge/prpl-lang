#!/usr/bin/env bash
# Replay the Examples walkthrough with the project zip and an offline installation.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
compiler="$(realpath "$1")"
scratch="$(mktemp -d "$root/target/journal-install.XXXXXXXX")"
echo "$scratch"
cd "$scratch"
mkdir home
export PATH="$(dirname "$compiler"):$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin"
export HOME="$scratch/home" PRPL_NO_CACHE=1
unzip -q "$root/site/benchmarks/ledger_scale.zip"
cmp "$compiler" "$(command -v prpl)"
work=$(mktemp -d "$scratch/run.XXXXXXXX")
src=examples/finance_ledger/scale
prpl build --level 3 --tree-shake --optimize "$src/main.prpl" -o "$work/scale"
gcc -std=c11 -O3 "$src/truth.c" -o "$work/truth"
runner=(python3 -B "$src/run.py" "$work/scale" "$work/truth" "$work/test.db" 1000000)
"${runner[@]}" > initial.json
if "${runner[@]}" --seed 17 > refused.out 2> refused.err; then
    echo "Changed input reused an existing journal" >&2
    exit 1
fi
test ! -s refused.out
grep -F 'job specification changed' refused.err
"${runner[@]}" > resumed.json
python3 -B - <<'PY'
import json
from pathlib import Path
a,b = [json.loads(Path(file).read_text()) for file in ("initial.json","resumed.json")]
assert a["counts"] == [900000,20000,20000,20000,40000]
assert a["resumed_at"] == 0 and b["resumed_at"] == 1000000
assert a["sha256"] == b["sha256"] == "59118b63c855e3c4a2489d889463f4310e3b842d7eed0199f99ff2ba48aae188"
print(a["sha256"])
PY
