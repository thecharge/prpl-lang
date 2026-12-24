#!/usr/bin/env bash
# From the unpacked project root, run either analysis in a fresh directory.
set -euo pipefail
export LC_ALL=C
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
work="$(mktemp -d "$PWD/results.XXXXXXXX")"
echo "$work"
check_file() {
    printf '%s  %s\n' "$1" "$2" | sha256sum --check
}
case "${1:-}" in
  taxi)
    input="${5:-benchmarks/taxi_demand/pickups.hours}"
    check_file 2c2e237bd528a0742cb9c474ec7aa329ae6a8730a6232daa3cccd3e439ca9831 "$input"
    prpl build --level 3 --optimize examples/taxi_demand/main.prpl -o "$work/forecast"
    "$work/forecast" "$input" "${2:-132}" "${3:-1}" "${4:-worst}" > "$work/report.txt"
    head -n 2 "$work/report.txt"
    for format in parquet png; do
        awk -v key="$format" '$1 == key { print $2 }' "$work/report.txt" | xxd -r -p > "$work/forecast.$format"
        test -s "$work/forecast.$format"
    done
    awk '/^svg / { printf "%s", substr($0, 5) }' "$work/report.txt" > "$work/forecast.svg"
    test -s "$work/forecast.svg"
    ;;
  power)
    input="${2:?Supply the original UCI zip file}"
    check_file 9f84b46ade8a2d8e1286ec4b2b6c2987a45a755c59f263be3b3b3d10dfbda3ff "$input"
    unzip -p "$input" household_power_consumption.txt > "$work/readings.txt"
    check_file 4259c9d7ece5dbee9ab8d53682baac68d791c864f0f64a52b4043cb3b90894b7 "$work/readings.txt"
    prpl build --level 3 --optimize examples/household_power/main.prpl -o "$work/power"
    (cd "$work" && ./power readings.txt 65536 all 15 > household.meter)
    grep '^rows ' "$work/household.meter"
    ;;
  *)
    echo 'Choose taxi [zone horizon day input] or power /path/to/uci.zip' >&2
    exit 2
    ;;
esac
