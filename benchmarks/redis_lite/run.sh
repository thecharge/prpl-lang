#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

out_path=""
save_flag=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --out)
            if [[ $# -lt 2 ]]; then
                echo "error: --out requires a path" >&2
                exit 2
            fi
            out_path="$2"
            shift 2
            ;;
        --save)
            save_flag=1
            shift
            ;;
        *)
            echo "usage: $0 [--out <path>] [--save]" >&2
            exit 2
            ;;
    esac
done

if [[ "$save_flag" -eq 1 && -n "${PRPL_GAUNTLET_RUN_DIR:-}" ]]; then
    echo "error: --save cannot be used during a gauntlet run" >&2
    exit 2
fi
if [[ -z "$out_path" && -n "${PRPL_GAUNTLET_RUN_DIR:-}" ]]; then
    out_path="${PRPL_GAUNTLET_RUN_DIR}/redis_lite.json"
fi

work=$(mktemp -d target/redis-lite.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
echo "Redis-Lite receipts in $work"
compiler=${PRPL:-target/release/prpl}
source_file=examples/redis_lite/server.prpl
"$compiler" check "$source_file"
"$compiler" fmt --check "$source_file"
"$compiler" spell --check "$source_file"
"$compiler" build --emit-c "$source_file" -o "$work/redis_lite.c"
gcc -O3 -std=c11 "$work/redis_lite.c" -lm -pthread -o "$work/redis_lite"

measure_args=("$work" "$work/redis_lite" --full --compiler "$compiler")
if [[ -n "$out_path" ]]; then
    measure_args+=(--out "$out_path")
fi
if [[ "$save_flag" -eq 1 ]]; then
    measure_args+=(--save)
fi
node benchmarks/redis_lite/measure.mjs "${measure_args[@]}"

gcc -O1 -g -std=c11 -no-pie -fsanitize=address,undefined -fno-sanitize-recover=all \
    "$work/redis_lite.c" -lm -pthread -o "$work/redis_lite-san"
node benchmarks/redis_lite/measure.mjs "$work" "$work/redis_lite-san"
echo "Redis-Lite ASan/UBSan TCP RESP & PUB/SUB verification passed."
