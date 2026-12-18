#!/usr/bin/env bash
# One new directory per run. A stale trace must never satisfy the span checks.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d target/router.XXXXXXXX)
echo "Router receipts in $work"
compiler=${PRPL:-target/release/prpl}
npm ci --prefix benchmarks/router --ignore-scripts --no-audit --no-fund
"$compiler" check benchmarks/router/main.prpl
"$compiler" build --emit-c benchmarks/router/main.prpl -o "$work/server.c"
gcc -std=c11 -O3 -march=native "$work/server.c" -pthread -lm -o "$work/prpl-router"
go build -o "$work/go-router" benchmarks/router/native.go
node benchmarks/router/compare.mjs "$work"
