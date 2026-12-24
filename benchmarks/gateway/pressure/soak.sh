#!/usr/bin/env bash
# Reuse the exact gateway from a pressure run. No deployment or remote listener.
set -euo pipefail
binary="$(realpath "$1")"
cd "$(dirname "$0")/../../.."
source_dir=benchmarks/gateway/pressure
work=$(mktemp -d "$PWD/target/gateway-soak.XXXXXXXX")
echo "Extended gateway run in $work"
export GOMAXPROCS=4 GOTOOLCHAIN=local PRPL_PRESSURE_GATEWAY="$binary"
go test -c -o "$work/soak" "$source_dir"/*.go
for workers in 8 4; do
    mkdir "$work/$workers"
    (cd "$work/$workers" && PRPL_THREADS="$workers" ../soak -test.timeout=3m)
done
python3 -B "$source_dir/soak.py" "$work" "$binary" 96
