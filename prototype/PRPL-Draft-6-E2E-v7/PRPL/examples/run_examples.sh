#!/bin/sh
# Runs every example on the PRPL VM and prints the commands and their output.
cd "$(dirname "$0")"
P="../vm/prpl"
run() { echo "\$ prpl $*"; $P "$@" 2>&1; echo "(exit code $?)"; echo; }
run run 01_adults.prpl
run run --level 2 02_errors.prpl
run run --level 2 --trace 03_parallel.prpl
run run --level 2 04_streams.prpl
run run --level 2 05_science.prpl
echo "\$ head -4 spring.csv"; head -4 spring.csv; echo
run test --level 3 06_proofs.prpl
run prove --level 3 06_proofs.prpl
run check --level 2 07_mistakes.prpl
run profile --level 2 --quiet 05_science.prpl
