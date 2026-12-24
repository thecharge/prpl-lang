#!/usr/bin/env bash
# Build the tokenizer without carrying any compiled files or saved models from a previous run.
set -euo pipefail
cd "$(dirname "$0")/.."
cli="$(realpath "$1")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export PRPL_NO_CACHE=1
runner=(uv run --no-project --with tokenizers==0.21.4 python -B)
"${runner[@]}" tests/language/bpe/reference.py "${@:2}"
python3 -B tests/hooks/test_bpe_models.py "$cli" "${@:2}" -v
mkdir -p "$work/examples/bpe_tokenizer"
example=examples/bpe_tokenizer
cp "$example"/{tokenizer.json,pkg.toml} "$work/$example/"
for package in core ffi python service; do
    mkdir "$work/$example/$package"
done
cp "$example/core/"{lib.prpl,pkg.toml} "$work/$example/core/"
cp "$example/ffi/"{lib.prpl,pkg.toml} "$work/$example/ffi/"
cp "$example/service/"{main.prpl,pkg.toml} "$work/$example/service/"
cp "$example/python/prpl_bpe.py" "$work/$example/python/"
test_path="$PWD/tests/language/bpe/test_native.py"
(
    cd "$work"
    "$cli" fmt --check "$example/core/lib.prpl"
    mkdir -p target/tokenizer-demo
    "$cli" build --shared --level 2 "$example/ffi/lib.prpl" -o target/tokenizer-demo/libprpl_bpe.so
    "$cli" fmt --check "$example/service/main.prpl"
    "$cli" build --level 2 "$example/service/main.prpl" -o target/tokenizer-demo/serve-bpe
    "${runner[@]}" "$test_path" target/tokenizer-demo/libprpl_bpe.so -v
)
