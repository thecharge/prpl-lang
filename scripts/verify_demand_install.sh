#!/usr/bin/env bash
# Verify both projects from one local offline installation without Python.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
compiler="$(realpath "$1")"
archive="$(realpath "$2")"
scratch="$(mktemp -d "$root/target/demand-check.XXXXXXXX")"
echo "$scratch"
cd "$scratch"
mkdir home
export PATH="$(dirname "$compiler"):$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin"
export HOME="$scratch/home" PRPL_NO_CACHE=1
unzip -q "$root/site/benchmarks/measurements.zip"
cmp "$compiler" "$(command -v prpl)"
run=examples/taxi_demand/replay.sh
head -n 10 benchmarks/taxi_demand/pickups.hours > incomplete.hours
if bash "$run" taxi 132 1 worst incomplete.hours > refused.txt 2>&1; then
    echo "Changed input was accepted" >&2
    exit 1
fi
grep -F 'incomplete.hours: FAILED' refused.txt
bash "$run" taxi 132 1 worst | tee taxi.log
result="$(head -1 taxi.log)"
grep -F 'trace 29 2025-01-20 00:00 -05:00 444.0 64.0 210.0' taxi.log
printf '%s  %s\n' 1e6713258dd6a7063b9dd79a1eec02351be804d644421c45fb1f1444cf0e181a "$result/report.txt" | sha256sum -c
for format in png parquet; do
    xxd -p "$result/forecast.$format" | tr -d '\n' > actual.hex
    awk -v key="$format" '$1 == key {printf "%s",$2}' "$result/report.txt" | cmp - actual.hex
done
printf '%s  %s\n' 48277964f28b59e0b0816623956bedb1fed0338b88ed69beff9277eb161cd720 "$result/forecast.svg" | sha256sum -c
if bash "$run" power incomplete.hours > refused.txt 2>&1; then
    echo "Changed meter archive was accepted" >&2
    exit 1
fi
grep -F 'incomplete.hours: FAILED' refused.txt
bash "$run" power "$archive" | tee power.log
result="$(head -1 power.log)"
grep -F 'rows 2075259 25979 2049280 1358' power.log
printf '%s  %s\n' 3ccfe0cba2dbc482e6510deb0c8da75e3cfb5e528018e737d00204f01f8a54dd "$result/household.meter" | sha256sum -c
