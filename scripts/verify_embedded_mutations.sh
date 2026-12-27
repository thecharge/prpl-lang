#!/usr/bin/env bash
# Keep each embedded component above the same threshold as the host runtime.
set -euo pipefail
cd "$(dirname "$0")/.."
docker run --rm --tmpfs /tmp:rw,exec,nosuid,nodev,size=512m --network none --pull never --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" \
    -v "$PWD:/workspace:ro" "$(docker/toolchain-image)" bash -eu -o pipefail -c '
    cd "$(mktemp -d)"
    src=crates/prpl-backend-c11/c_src
    mkdir -p "$src" formal/cbmc
    for file in embedded_slab.c embedded_irq.h embedded_dma.h; do
        harness="formal/cbmc/harness_${file%.*}.c"
        cp "/workspace/$src/$file" "$src/"
        cp "/workspace/$harness" formal/cbmc/
        printf "includePaths:\n  - .*/%s$\nexcludePaths:\n  - .*harness_.*$\n" "$file" > mull.yml
        clang-16 -std=c11 -O1 -g -grecord-command-line -fsanitize=address,undefined \
            -fno-sanitize-recover=all -fpass-plugin=/usr/lib/mull-ir-frontend-16 "$harness" -o sample
        mull-runner --workers=4 ./sample > results 2>&1 || { cat results; exit 1; }
        score=$(sed -n "s/.*Mutation score: \\([0-9]*\\)%.*/\\1/p" results | tail -n 1)
        echo "Mull-16 mutation score on $file: ${score:-0}%"
        if [[ -z "$score" || "$score" -lt 80 ]]; then
            cat results >&2
            exit 1
        fi
    done
'
