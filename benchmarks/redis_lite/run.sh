#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d target/redis-lite.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
echo "Redis-Lite receipts in $work"
compiler=${PRPL:-target/release/prpl}
source_file=examples/redis_lite/server.prpl
"$compiler" check "$source_file"
"$compiler" fmt --check "$source_file"
"$compiler" spell --check "$source_file"
"$compiler" build --emit-c "$source_file" -o "$work/redis_lite.c"
gcc -O3 -std=c11 "$work/redis_lite.c" -lm -pthread -o "$work/redis_lite"
node benchmarks/redis_lite/measure.mjs "$work" "$work/redis_lite" --save
gcc -O1 -g -std=c11 -no-pie -fsanitize=address,undefined -fno-sanitize-recover=all \
    "$work/redis_lite.c" -lm -pthread -o "$work/redis_lite-san"
node benchmarks/redis_lite/measure.mjs "$work" "$work/redis_lite-san"
echo "Redis-Lite ASan/UBSan TCP RESP & PUB/SUB verification passed."
