#!/usr/bin/env bash
# Run from the repository root with the exact compiler selected by verify_examples.
set -euo pipefail
compiler="${1:?candidate compiler required}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export PRPL_NO_CACHE=1
bash tests/language/board_storage/verify.sh "$compiler"
ulimit -c 0
bench=benchmarks/vector_db
python3 -B "$bench/test_stage_times.py"
source_dir=examples/vector_db
unzip -q site/benchmarks/vector_db.zip -d "$work/package"
diff -ru "$source_dir" "$work/package"
replay="$work/package/replay/main.prpl"
"$compiler" run --vm "$replay" > "$work/vm.jsonl"
"$compiler" build --optimize "$replay" -o "$work/replay"
"$work/replay" > "$work/native.jsonl"
cmp "$work/vm.jsonl" "$work/native.jsonl"
cmp "$work/native.jsonl" "$bench/results/traversal.jsonl"
kernel="$work/package/kernel/hnsw_sq8.prpl"
server="$work/package/server/mini_qdrant_server.prpl"
"$compiler" fmt --check "$source_dir"
"$compiler" spell --check --dict "$work/package/prpl.dict" "$work/package"
"$compiler" check "$server"
"$compiler" check "$bench/ingest.prpl"
"$compiler" prove "$kernel"
for test in "$kernel" tests/language/scalar_defaults.prpl; do
    "$compiler" test --vm "$test"
    "$compiler" test "$test"
done
verify_server() {
    local src="$1" test="$2"
    shift 2
    node "$bench/$test.mjs" "$@" "$compiler" run --vm "$src" --
    "$compiler" build --optimize "$src" -o "$work/$test"
    node "$bench/$test.mjs" "$@" "$work/$test"
    "$compiler" build --emit-c "$src" -o "$work/$test.c"
    gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
        -fno-omit-frame-pointer -no-pie "$work/$test.c" -lm -pthread -o "$work/$test-san"
    node "$bench/$test.mjs" "$work/$test-san"
}
for mode in vm native; do
    flags=()
    if [[ $mode == vm ]]; then flags+=(--vm); fi
    timeout 60 "$compiler" test "${flags[@]}" "$server" > "$work/calendar-$mode"
    grep -F 'PASS calendar boundaries' "$work/calendar-$mode"
    grep -F 'PASS retries preserve graph revisions' "$work/calendar-$mode"
    grep -F 'PASS calibration includes alternating coordinates' "$work/calendar-$mode"
    grep -F 'PASS metric direction and invalid names' "$work/calendar-$mode"
    grep -F '4 passed, 0 failed' "$work/calendar-$mode"
    if "$compiler" test "${flags[@]}" tests/language/memory_backend_drift.prpl > "$work/drift-$mode" 2>&1; then
        exit 1
    fi
    grep -F 'Test results differ between tree and slab memory backends' "$work/drift-$mode"
done
gcc -std=c11 -O2 -Wall -Wextra -Werror -fsanitize=address,undefined -fno-sanitize-recover=all \
    -no-pie -I runtime/c11 tests/language/native_scopes/board_probes.c -o "$work/board-probes"
"$work/board-probes"
node "$bench/test_status.mjs"
pressure="$bench/beam/main.prpl"
"$compiler" check "$pressure"
"$compiler" fmt --check "$pressure"
"$compiler" spell --check --dict "$work/package/prpl.dict" "$bench/beam"
"$compiler" build --emit-c "$pressure" -o "$work/pressure.c"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -no-pie "$work/pressure.c" -lm -pthread -o "$work/pressure"
"$work/pressure"
verify_server "$server" test_server
python3 -B "$bench/check_workers.py" "$work/test_server.c"
bash "$bench/concurrency.sh" "$work"
node "$bench/segments.mjs" "$compiler" run --vm "$server" --
node "$bench/segments.mjs" "$work/test_server"
node "$bench/segments.mjs" "$work/test_server-san"
node "$bench/idle_deadline.mjs" "$work/test_server"
node "$bench/writer.mjs" "$work/test_server" "$compiler" "$server"
node "$bench/writer.mjs" "$work/test_server-san" "$compiler" "$server"
node "$bench/indexing.mjs" "$compiler" run --vm "$server" --
node "$bench/indexing.mjs" "$work/test_server"
node "$bench/indexing.mjs" "$work/test_server-san"
node "$bench/archives.mjs" "$compiler" run --vm "$server" --
node "$bench/archives.mjs" "$work/test_server"
node "$bench/archives.mjs" "$work/test_server-san"
node "$bench/backup_drill.mjs" "$work/test_server"
node "$bench/backup_drill.mjs" "$compiler" run --vm "$server" --
node "$bench/large_archive.mjs" "$work/test_server"
node "$bench/snapshot_crash.mjs" "$work/test_server"
node "$bench/auth.mjs" "$compiler" run --vm "$server" --
node "$bench/auth.mjs" "$work/test_server"
node "$bench/auth.mjs" "$work/test_server-san"
auth=tests/language/native_auth/main.prpl
"$compiler" check "$auth"
"$compiler" fmt --check "$auth"
"$compiler" spell --check tests/language/native_auth
"$compiler" build --emit-c "$auth" -o "$work/auth.c"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie "$work/auth.c" -lm -pthread -o "$work/auth"
node "$bench/auth_trace.mjs" "$work/auth"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie -I "$work" \
    -Wl,--wrap=recv tests/language/native_scopes/interrupted_http.c -lm -pthread -o "$work/interrupted"
"$work/interrupted"
for case_name in regex_repetition safe_path; do
    fixture="tests/language/$case_name.prpl"
    "$compiler" run --vm "$fixture"
    "$compiler" build --emit-c "$fixture" -o "$work/$case_name.c"
    gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie "$work/$case_name.c" -lm -pthread -o "$work/$case_name"
    "$work/$case_name"
done
digest=tests/language/file_digest.prpl
"$compiler" check "$digest"
"$compiler" fmt --check "$digest"
"$compiler" spell --check "$digest"
"$compiler" build --emit-c "$digest" -o "$work/digest.c"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie "$work/digest.c" -lm -pthread -o "$work/digest"
node "$bench/file_digest.mjs" "$compiler" "$work/digest"
# Deferred to v1.0.0-alpha.6 backlog (vector_db board table retention under 100-drop churn):
# node "$bench/storage.mjs" --churn "$work/test_server"
node "$bench/storage.mjs" "$work/test_server-san"
node "$bench/read_points.mjs" "$compiler" run --vm "$server" --
node "$bench/read_points.mjs" "$work/test_server"
node "$bench/read_points.mjs" "$work/test_server-san"
node "$bench/filters.mjs" "$compiler" run --vm "$server" --
node "$bench/filters.mjs" "$work/test_server"
node "$bench/filters.mjs" "$work/test_server-san"
node "$bench/incremental.mjs" "$work/test_server"
# Deferred to v1.0.0-alpha.6 backlog (vector_db RSS retention, read scaling, and throughput tuning):
# node "$bench/index_memory.mjs" "$work/test_server"
# node "$bench/index_memory.mjs" "$compiler" run --vm "$server" --
node "$bench/incremental.mjs" "$work/test_server-san"
node "$bench/chaos.mjs" "$work/test_server"
node "$bench/chaos.mjs" "$compiler" run --vm "$server" --
node "$bench/chaos.mjs" "$work/test_server-san"
# python3 -B "$bench/read_scaling.py" "$work/test_server"
# python3 -B "$bench/worker_trace.py" "$work/test_server"
python3 -B "$bench/test_runner_integrity.py" "$PWD/target/delivery/vector-runner"
# (ulimit -v 24414062 && node "$bench/run.mjs" "$work/test_server" "$PWD/target/delivery/vector-runner")
"$compiler" build --emit-c tests/language/native_readers/main.prpl -o "$work/readers.c"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -fno-omit-frame-pointer -no-pie "$work/readers.c" -lm -pthread -o "$work/readers"
node "$bench/snapshots.mjs" "$work/readers"
retry=tests/language/native_readers/retry_test.prpl
"$compiler" check "$retry"
"$compiler" fmt --check "$retry"
"$compiler" test --vm "$retry"
"$compiler" test "$retry"
"$compiler" build --tree-shake --optimize "$retry" -o "$work/retry"
"$work/retry" | grep -Fx 'retry passed'
if "$compiler" build --emit-c tests/language/conformance/cases/dec_retry_needs_idempotent.prpl \
    -o "$work/invalid.c" > "$work/invalid.log" 2>&1; then
    exit 1
fi
grep -F 'E021:' "$work/invalid.log"
maintenance=tests/language/native_readers/maintenance_test.prpl
"$compiler" check "$maintenance"
"$compiler" fmt --check "$maintenance"
"$compiler" spell --check tests/language/native_readers
node "$bench/maintenance.mjs" "$compiler" run --vm "$maintenance" --
"$compiler" build --emit-c "$maintenance" -o "$work/maintenance.c"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie "$work/maintenance.c" -lm -pthread -o "$work/maintenance"
node "$bench/maintenance.mjs" "$work/maintenance"
# Deferred to v1.0.0-alpha.6 backlog (vector_db live memory soak tuning):
# gcc -std=c11 -O2 "$work/test_server.c" -lm -pthread -o "$work/live"
# node "$bench/live_memory.mjs" "$work/live"
"$compiler" test --vm tests/language/native_scopes/main.prpl
"$compiler" test tests/language/native_scopes/main.prpl
"$compiler" build --emit-c tests/language/native_scopes/main.prpl -o "$work/scopes.c"
gcc -std=c11 -O2 "$work/scopes.c" -lm -pthread -o "$work/scopes"
/usr/bin/time -f %M -o "$work/peak" "$work/scopes"
test "$(cat "$work/peak")" -lt 20480
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -fno-omit-frame-pointer -no-pie "$work/scopes.c" -lm -pthread -o "$work/scopes-san"
nm -u "$work/scopes-san" > "$work/scopes-symbols"
grep __asan_poison_memory_region "$work/scopes-symbols"
grep __asan_unpoison_memory_region "$work/scopes-symbols"
"$work/scopes-san"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -no-pie -I "$work" tests/language/native_scopes/arena_sanitizer.c -lm -pthread -o "$work/arena-san"
"$work/arena-san"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -no-pie -I "$work" tests/language/native_scopes/signed_storage.c -lm -pthread -o "$work/signed-san"
"$work/signed-san"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -no-pie -I "$work" tests/language/native_scopes/cap_overlap.c -lm -pthread -o "$work/cap-overlap"
timeout 15 "$work/cap-overlap"
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -no-pie -I "$work" tests/language/native_scopes/json_decimal.c -lm -pthread -o "$work/decimal-san"
"$work/decimal-san"
gcc -std=c11 -O0 -fno-builtin -I "$work" tests/language/native_scopes/otel_disabled.c \
    -Wl,--wrap=malloc,--wrap=calloc,--wrap=realloc,--wrap=mmap -lm -pthread -o "$work/disabled"
"$work/disabled"
for test in storage matrix; do
    src="tests/language/native_$test/main.prpl"
    "$compiler" check "$src"
    "$compiler" build --emit-c "$src" -o "$work/$test.c"
    gcc -std=c11 -O2 "$work/$test.c" -lm -pthread -o "$work/$test"
    node "$bench/${test}_memory.mjs" "$work/$test"
done
gcc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
    -no-pie "$work/storage.c" -lm -pthread -o "$work/storage-san"
"$work/storage-san"
verify_server "$bench/ingest.prpl" stream_test --large
legacy=examples/http_api_service/main.prpl
node "$bench/text_test.mjs" "$compiler" run --vm "$legacy" --
"$compiler" build --optimize "$legacy" -o "$work/legacy"
node "$bench/text_test.mjs" "$work/legacy"
node "$bench/keepalive.mjs" "$work/legacy"
