#!/usr/bin/env bash
# Test generated server code. Never mix the TSan and ASan runtimes.
set -euo pipefail
work="${1:?generated server directory required}"
bench="$(dirname "$0")"
flags=(-std=c11 -O1 -g -no-pie -fno-omit-frame-pointer -fno-sanitize-recover=all -I "$work")
gcc "${flags[@]}" -fsanitize=address,undefined "$bench/partition_probe.c" -lm -pthread -o "$work/partitions"
timeout 20 "$work/partitions"
timeout 90 node "$bench/concurrency.mjs" "$work/test_server-san"
export TSAN_OPTIONS=detect_deadlocks=1:halt_on_error=1
# GCC TSan needs a non-conflicting shadow region. Scope the layout to these children.
layout=(setarch "$(uname -m)" -R)
gcc "${flags[@]}" -fsanitize=thread "$bench/partition_probe.c" -lm -pthread -o "$work/partitions-tsan"
"${layout[@]}" timeout 20 "$work/partitions-tsan"
gcc "${flags[@]}" -fsanitize=thread "$work/test_server.c" -lm -pthread -o "$work/test_server-tsan"
"${layout[@]}" timeout 90 node "$bench/concurrency.mjs" "$work/test_server-tsan"
