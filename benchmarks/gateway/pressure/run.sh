#!/usr/bin/env bash
# Keep the gateway alive through a warmup, six healthy batches and twelve outages.
set -euo pipefail
cd "$(dirname "$0")/../../.."
source_dir=benchmarks/gateway/pressure
compiler=${PRPL:-target/release/prpl}
work=$(mktemp -d "$PWD/target/pressure.XXXXXXXX")
echo "Pressure run in $work"
export GOMAXPROCS=4 GOTOOLCHAIN=local PRPL_NO_CACHE=1
go vet "$source_dir"/*.go
go build -trimpath -o "$work/pressure" "$source_dir"/*.go
"$compiler" build --emit-c examples/gateway/server.prpl -o "$work/gateway.c"
gcc -O3 -std=c11 "$work/gateway.c" -lm -pthread -o "$work/gateway"
for workers in 8 4; do
    mkdir "$work/$workers"
    (cd "$work/$workers" && PRPL_THREADS="$workers" ../pressure ../gateway)
done
python3 -B "$source_dir/receipt.py" "$work" "$compiler" "$work/4" "$work/8"
