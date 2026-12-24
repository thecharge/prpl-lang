#!/usr/bin/env bash
# Compile, check instrumentation, and execute one native sanitizer test.
set -euo pipefail
mode="${1:?missing sanitizer}"
binary="${2:?missing test binary}"
shift 2
layout=()
runner=()
case "$mode" in
    address,undefined) symbols=(__asan_init __ubsan_handle_) ;;
    thread)
        symbols=(__tsan_init)
        # TSan reserves a fixed shadow region. Change only this test process.
        layout=(-fno-pie -no-pie)
        runner=(setarch "$(uname -m)" -R --)
        ;;
    *) echo "Unsupported native sanitizer: $mode" >&2; exit 2 ;;
esac
ld_flag=()
if command -v mold >/dev/null 2>&1; then
    ld_flag=(-fuse-ld=mold)
fi
gcc -std=c11 -O1 -g -Wall -Wextra -Werror -fno-omit-frame-pointer \
    -fsanitize="$mode" -fno-sanitize-recover=all "${ld_flag[@]}" "${layout[@]}" "$@" -lm -pthread -o "$binary"
nm -u "$binary" > "$binary.symbols"
for symbol in "${symbols[@]}"; do
    grep -F "$symbol" "$binary.symbols" >/dev/null || {
        echo "Missing sanitizer instrumentation: $symbol" >&2
        exit 1
    }
done
"${runner[@]}" "$binary"
