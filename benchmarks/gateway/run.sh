#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d target/gateway.XXXXXXXX)
echo "Gateway receipts in $work"
compiler=${PRPL:-target/release/prpl}
source_file=examples/gateway/server.prpl
"$compiler" check "$source_file"
"$compiler" fmt --check "$source_file"
"$compiler" spell --check "$source_file"
"$compiler" build --emit-c "$source_file" -o "$work/gateway.c"
gcc -O3 -std=c11 "$work/gateway.c" -lm -pthread -o "$work/gateway"
node benchmarks/gateway/measure.mjs "$work" "$work/gateway" off
"$compiler" build examples/gateway/lookup/main.prpl -o "$work/upstream"
python3 -B benchmarks/gateway/mixed.py "$work"
gcc -O1 -g -std=c11 -no-pie -fsanitize=address,undefined -fno-sanitize-recover=all \
    "$work/gateway.c" -lm -pthread -o "$work/gateway-san"
mkdir "$work/instrumented"
node benchmarks/gateway/measure.mjs "$work/instrumented" "$work/gateway-san" stream
python3 -B benchmarks/gateway/evidence.py "$work" "$compiler"
echo "Gateway ASan/UBSan failover verification passed."
