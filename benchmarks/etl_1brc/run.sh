#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d target/etl.XXXXXXXX)
echo "ETL receipts in $work"
compiler=${PRPL:-target/release/prpl}
source_file=examples/etl_1brc/main.prpl
cp examples/etl_1brc/{main.prpl,pkg.toml,log.csv} "$work/"
"$compiler" check "$source_file"
"$compiler" fmt --check "$source_file"
"$compiler" spell --check "$source_file"
"$compiler" build --emit-c "$source_file" -o "$work/etl.c"
grep -q 'pv_std_frame("group_fixed",' "$work/etl.c"
grep -q 'while (pv_next_window(' "$work/etl.c"
grep -q 'prpl_run_chunks(count, pv_fixed_scan, parts)' "$work/etl.c"
grep -q 'prpl_run_lanes(count, prpl_chunk_work, &work)' "$work/etl.c"
grep -q 'int64_t workers = 16;.*prpl_cap_start(workers)' "$work/etl.c"
if grep -q '^#pragma message(PRPL_MSG_CAP_ORDERED)' "$work/etl.c"; then exit 1; fi
gcc -std=c11 -Wall -Wextra -Werror -Wconversion -fsyntax-only "$work/etl.c"
gcc -O3 -std=c11 "$work/etl.c" -lm -pthread -o "$work/etl"
node benchmarks/etl_1brc/measure.mjs "$work" "$compiler"
gcc -O1 -g -std=c11 -no-pie -fsanitize=address,undefined -fno-sanitize-recover=all \
    "$work/etl.c" -lm -pthread -o "$work/etl-san"
nm "$work/etl-san" | grep '__asan_init' >/dev/null
nm "$work/etl-san" | grep '__ubsan_handle_' >/dev/null
PRPL_THREADS=16 "$work/etl-san" "$work/stations.txt" "$work/log.csv" > "$work/sanitized.txt"
zig cc -O1 -g -std=c11 -fsanitize=thread "$work/etl.c" -lm -pthread -o "$work/etl-tsan"
nm "$work/etl-tsan" | grep '__tsan_init' >/dev/null
PRPL_THREADS=16 "$work/etl-tsan" "$work/short.txt" "$work/log.csv" > "$work/threaded.txt"
node --input-type=module - "$work" <<'JS'
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {readFileSync as read} from "node:fs";
const folder = process.argv[2];
const results = JSON.parse(read(folder+"/etl.json","utf8"));
const result = results.at(-1);
assert.equal(createHash("sha256").update(read(folder+"/threaded.txt")).digest("hex"), results[0].sha256);
assert.equal(result.rows,10000000);
assert.equal(createHash("sha256").update(read(folder+"/sanitized.txt")).digest("hex"), result.sha256);
console.log("Sanitized 10M checksum matched.");
JS
