#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d target/wasm-edge.XXXXXXXX)
echo "Edge receipts in $work"
compiler=${PRPL:-target/release/prpl}
PRPL_NO_CACHE=1 python3 -B benchmarks/wasm_edge/replies.py "$compiler" "$work"
source_file=examples/wasm_edge/main.prpl
"$compiler" check "$source_file"
"$compiler" fmt --check "$source_file"
"$compiler" spell --check "$source_file"
"$compiler" build --emit-c "$source_file" -o "$work/edge.c"
gcc -std=c11 -O2 "$work/edge.c" -lm -pthread -o "$work/edge"
node benchmarks/wasm_edge/compare.mjs "$work" "$compiler"
gcc -std=c11 -O1 -g -no-pie -fsanitize=address,undefined -fno-sanitize-recover=all \
    "$work/edge.c" -lm -pthread -o "$work/edge-san"
printf -v input '%s' "$work/readings.json"
files=()
for ((i=0;i<100;i++)); do files+=("$input"); done
"$work/edge-san" "${files[@]}" > "$work/sanitized.txt"
node --input-type=module - "$work" <<'JS'
import assert from "node:assert/strict";
import {readFileSync as read} from "node:fs";
const folder = process.argv[2];
const {expected} = JSON.parse(read(folder+"/edge.json","utf8"));
assert.equal(read(folder+"/sanitized.txt","utf8"),expected.repeat(100));
console.log("100 sanitized C11 results matched.");
JS
