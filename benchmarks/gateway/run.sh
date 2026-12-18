#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d target/gateway.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
echo "Gateway receipts in $work"
compiler=${PRPL:-target/release/prpl}
source_file=examples/gateway/server.prpl
"$compiler" check "$source_file"
"$compiler" fmt --check "$source_file"
"$compiler" spell --check "$source_file"
"$compiler" build --emit-c "$source_file" -o "$work/gateway.c"
gcc -O3 -std=c11 "$work/gateway.c" -lm -pthread -o "$work/gateway"
node benchmarks/gateway/measure.mjs "$work" "$work/gateway" --save
gcc -O1 -g -std=c11 -no-pie -fsanitize=address,undefined -fno-sanitize-recover=all \
    "$work/gateway.c" -lm -pthread -o "$work/gateway-san"
node benchmarks/gateway/measure.mjs "$work" "$work/gateway-san"
echo "Gateway ASan/UBSan failover verification passed."
