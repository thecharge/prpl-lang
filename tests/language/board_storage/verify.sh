#!/usr/bin/env bash
# Compile the same programs for the VM, native tests and instrumented generated C.
set -euo pipefail
compiler=${1:?candidate compiler required}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export PRPL_NO_CACHE=1
src=tests/language/board_storage
valid="$src/main.prpl"
bad=tests/language/board_storage_invalid/main.prpl
for program in "$valid" "$bad"; do
    "$compiler" check "$program"
    "$compiler" fmt --check "$program"
    "$compiler" spell --check "$program"
done
"$compiler" test --vm "$valid"
"$compiler" test "$valid"
for engine in vm native; do
    flags=()
    if [[ $engine == vm ]]; then flags+=(--vm); fi
    if "$compiler" run "${flags[@]}" "$bad" > "$work/rejected" 2>&1; then
        echo "Unexpected acceptance of an unknown storage policy" >&2
        exit 1
    fi
    grep -F 'F005' "$work/rejected"
    grep -F 'board.open expects' "$work/rejected"
    "$compiler" run "${flags[@]}" "$valid"
done
"$compiler" build --emit-c "$valid" -o "$work/strategy.c"
for file in "$work/strategy.c" "$src/ownership.c"; do
    gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
        -no-pie -I "$work" "$file" -lm -pthread -o "$work/check"
    nm "$work/check" > "$work/symbols"
    grep -q __asan_init "$work/symbols"
    grep -q __ubsan_handle "$work/symbols"
    "$work/check"
done
