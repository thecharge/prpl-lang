#!/usr/bin/env bash
# Compare two clean local compiler builds, then run all four packaged tools offline.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source scripts/build_release_cli.sh
source scripts/reproducible_builds.sh
source scripts/pack_cli_archive.sh
check_release_compiler_environment
# Resolve the browser test runner before restricting the build toolchain.
node_runner="$(command -v node)"
export PATH="$(release_tool_path)"
VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
compare_release_pair "$1" "$2"
OUT_DIR="$(mktemp -d -t prpl-linux-install.XXXXXXXX)"
trap 'rm -rf -- "$OUT_DIR"' EXIT
echo "$OUT_DIR"
archive="prpl-v${VERSION}-linux-x86_64.tar.gz"
for label in a b; do
    compiler="$1"
    shift
    "$compiler" help --man > "$OUT_DIR/prpl.1"
    pack_cli_archive "$compiler" "$OUT_DIR/$label" "$OUT_DIR/$label.tar.gz"
done
compare_release_pair "$OUT_DIR/a.tar.gz" "$OUT_DIR/b.tar.gz"
cd "$OUT_DIR"
ln a.tar.gz "$archive"
sha256sum "$archive" > SHA256SUMS.txt
cp "$ROOT/scripts/install.sh" "$OUT_DIR/install.sh"
bash "$ROOT/scripts/install.sh" --prefix "$PWD/prefix" --archive "$PWD/$archive"
bin="$PWD/prefix/bin"
for tool in prpl prpl-jq prpl-grep prpl-task; do
    cmp "$bin/$tool" "a/prpl-v$VERSION/$tool"
done
"$bin/prpl-task" -V | grep -Fx "prpl-task $VERSION"
python3 -B "$ROOT/tests/hooks/test_task_delivery.py" "$bin/prpl-task"
"$bin/prpl" --version | grep -Fx "prpl $VERSION"
"$bin/prpl-jq" -V | grep -F "prpl-jq $VERSION ("
"$bin/prpl-grep" -V | grep -F "prpl-grep $VERSION ("
printf '%s\n' '{"id":3}' | "$bin/prpl-jq" '{x: .id}' | grep -Fx '{"x":3}'
printf '%s\n' 'gateway' 'up' 'gateway' > requests.log
"$bin/prpl-grep" -c -F gateway requests.log | grep -Fx 2
cp "$ROOT/examples/01_hello.prpl" .
run_release_compiler "$bin/prpl" run --vm 01_hello.prpl | grep -Fx 'Hello, PRPL!'
run_release_compiler "$bin/prpl" build 01_hello.prpl -o "$PWD/hello"
./hello | grep -Fx 'Hello, PRPL!'
cd "$ROOT"
python3 -B scripts/verify_quickstart.py "$bin/prpl"
python3 -B tests/hooks/test_buffer_guide.py "$bin/prpl" --native-only
python3 -B tests/hooks/test_gateway_lifecycle.py "$bin/prpl" --installed
python3 -B tests/hooks/test_gateway_monitor.py "$bin/prpl" --installed
python3 -B tests/hooks/test_embedded_results.py "$bin/prpl" --installed
"$node_runner" web/test_install_quickstart.mjs "$OUT_DIR/$archive"
cargo build --locked -p prpl-interop --example station_archive
bash scripts/verify_station_install.sh "$bin/prpl" "${CARGO_TARGET_DIR:-$ROOT/target}/debug/examples/station_archive"
