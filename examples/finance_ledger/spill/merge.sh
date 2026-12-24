#!/usr/bin/env bash
# One bounded sort per partition, followed by a single numeric merge.
set -euo pipefail
export LC_ALL=C
worker="$(realpath "$1")"
source_file="$(realpath "$2")"
rows="$3"
count="$4"
truth="$(realpath "$5")"
out="$(realpath "$6")"
[[ "$rows" =~ ^[1-9][0-9]{0,5}$ && "$count" =~ ^[1-9][0-9]{0,9}$ ]]
(( rows <= 125000 && count <= 64 * rows ))
mkdir "$out"
cd "$out"
export TMPDIR="$PWD"
split --lines="$rows" --filter='sort -t "|" -k1,1n --parallel=1 -S 16M > "$FILE"' "$source_file" run-
runs=(run-*)
(( ${#runs[@]} > 0 && ${#runs[@]} <= 64 ))
sort -m --batch-size=64 -t '|' -k1,1n --parallel=1 -S 16M "${runs[@]}" -o ordered
prlimit --as=33554432 -- "$worker" ordered "$count" > report
head -n -1 report | cmp - "$truth"
tail -1 report | grep -E '^arithmetic_ns [1-9][0-9]*$'
