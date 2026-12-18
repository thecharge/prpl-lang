#!/usr/bin/env bash
# Assemble a private observer with the actual application sources and unchanged kernel.
set -euo pipefail
compiler=${1:?compiler required}
output=${2:?binary path required}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -R examples/vector_db/{kernel,server} "$stage/"
cp benchmarks/vector_db/recall/observer.prpl "$stage/server/"
entry="$stage/server/mini_qdrant_server.prpl"
test "$(grep -c ', handle_request, 0,' "$entry")" -eq 1
sed -i 's/, handle_request, 0,/, observe, 0,/' "$entry"
"$compiler" check "$entry"
"$compiler" build --emit-c "$entry" -o "$stage/observer.c"
gcc -std=c11 -O3 -march=native "$stage/observer.c" -lm -pthread -o "$output"
