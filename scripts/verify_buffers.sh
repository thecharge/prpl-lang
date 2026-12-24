#!/usr/bin/env bash
# Verify a generated library with C, C++, Python, NumPy, Arrow and DLPack consumers.
set -euo pipefail
cd "$(dirname "$0")/.."
cli="$(realpath "$1")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
source_dir=tests/language/native_buffers
input="$source_dir/series.prpl"
lib="$work/libseries.so"
"$cli" fmt --check "$input"
printf '%s' previous > "$lib"
mkdir "$work/series.h"
if "$cli" build --shared --level 2 "$input" -o "$lib"; then
    echo "Expected the blocked header destination to fail" >&2
    exit 1
fi
test "$(cat "$lib")" = previous
rmdir "$work/series.h"
if "$cli" build --shared --level 2 "$input" -o "$work/series.h"; then
    echo "Expected a shared header and library collision to fail" >&2
    exit 1
fi
test ! -e "$work/series.h"
"$cli" build --shared --level 2 "$input" -o "$lib"
flags=(-Wall -Wextra -Werror -I "$work")
cc -std=c11 "${flags[@]}" "$source_dir/consumer.c" "$lib" -o "$work/caller"
"$work/caller"
c++ -std=c++17 "${flags[@]}" "$source_dir/consumer.cpp" "$lib" -o "$work/caller_cpp"
"$work/caller_cpp"
uv run --no-project --with numpy==2.2.6 --with pyarrow==19.0.1 --with cffi==1.17.1 \
    python -B python/test_prpl_buffers.py "$lib" -v
uv run --no-project --with numpy==2.2.6 --with pyarrow==19.0.1 --with cffi==1.17.1 \
    python -B tests/hooks/test_buffer_guide.py "$cli"
