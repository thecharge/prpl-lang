#!/usr/bin/env bash
# Replay the analysis with a local compiler installation and the separately built Arrow helper.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
compiler="$(realpath "$1")"
archive="$(realpath "$2")"
work="$(mktemp -d -t prpl-station-install.XXXXXXXX)"
trap 'rm -rf -- "$work"' EXIT
echo "$work"
mkdir "$work/home"
cd "$work"
cp "$root"/examples/etl_1brc/analysis/{main.prpl,pkg.toml,temperatures.csv,stations.csv} .
cp "$archive" ./station_archive

clean_run() {
    env -i HOME="$work/home" PATH="/usr/local/bin:/usr/bin:/bin" PRPL_NO_CACHE=1 \
        strace -f -qq -s 4096 -e trace=execve,execveat -o "$1.trace" "${@:2}"
}

clean_run compiler "$compiler" build --level 3 main.prpl -o station
clean_run summary ./station stations.csv temperatures.csv > summary.txt
test "$(grep -c '^reject ' summary.txt)" -eq 7
test "$(grep -c '^row ' summary.txt)" -eq 23
grep -Fx 'row Hill|422|4|36|115|3' summary.txt
grep -Fx 'fit Port, East|120.0|2.0' summary.txt
grep -Fx 'peak Port, East|4|16' summary.txt
grep -Fx 'peak Hill|gap' summary.txt
grep -Fx 'fit Ridge|insufficient' summary.txt
if clean_run failed ./station stations.csv temperatures.csv Ridge > failed.svg 2> error.txt; then
    echo "Expected an insufficient series to fail." >&2
    exit 1
fi
test ! -s failed.svg
grep -F 'trend needs two or more samples' error.txt
clean_run plot ./station stations.csv temperatures.csv "Port, East" > port.svg
test "$(grep -c '<circle ' port.svg)" -eq 32
grep -F '<title id="heading">Port, East temperature and residuals</title>' port.svg
clean_run rows ./station stations.csv temperatures.csv --rows |
    clean_run export ./station_archive readings.parquet |
    grep -Fx 'records=30 accepted=23 rejected=7 tenths=2364'
test "$(head -c 4 readings.parquet)" = PAR1
test "$(tail -c 4 readings.parquet)" = PAR1
if grep -iE 'execve(at)?\([^"]*"([^"]*/)?python[0-9.]*"' ./*.trace; then
    echo "Unexpected Python process in the native replay." >&2
    exit 1
fi
