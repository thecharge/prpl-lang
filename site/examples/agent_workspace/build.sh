#!/usr/bin/env bash
# Build the Linux x86-64 client without changing the project's Zig installation.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cli=$(realpath "${1:?pass the PRPL compiler path}")
mkdir -p "${2:-$root/target/agent-workspace}"
cd "${2:-$root/target/agent-workspace}"
work=$PWD
version=1.1.0
base=https://release.files.ghostty.org/libghostty-vt/$version
src=libghostty-vt-$version
zig=zig-x86_64-linux-0.17.0
verify() {
    printf '%s  %s\n' "$2" "$1" | sha256sum --check
}
fetch() {
    local file=${1##*/}
    if [[ ! -f $file ]]; then
        curl --fail --silent --show-error --location --retry 2 "$1" -o "$file.part"
        verify "$file.part" "$2"
        mv "$file.part" "$file"
    fi
    verify "$file" "$2"
}
fetch "$base/$src.tar.gz" e6bc7f1299b57c74c61fbf8d8a05cc102974d0a848731dae568bb7a362eee570
fetch "$base/$src-deps.tar.gz" a4165a3ad16193a0740eb77d1b1379d43cfd90f42d42a89bf74ce21794eb5ac8
fetch "https://ziglang.org/download/0.17.0/$zig.tar.xz" 1cbe9df9f27e6b78d14ccbca43b6703a404ef79ef1c463de901d7f088d4e2026
for file in "$src.tar.gz" "$src-deps.tar.gz" "$zig.tar.xz"; do
    tar -xf "$file"
done
verify "$src/LICENSE" 386211873e5b7a02f663ae4d7adf96285999f91608f8f9f31fecfd0f4095e6f1
cp "$src/LICENSE" LICENSE.libghostty-vt
(
    cd "$src"
    # Avoid attributing the enclosing PRPL repository's tags to the extracted library.
    export GIT_CEILING_DIRECTORIES="$work"
    export ZIG_GLOBAL_CACHE_DIR="$work/global" ZIG_LOCAL_CACHE_DIR="$work/local"
    "$work/$zig/zig" build --system "$work/$src-deps" -Demit-lib-vt -Doptimize=ReleaseFast \
        --prefix "$work/vt" -j4
)
"$cli" build --level 2 --shared "$here/workspace.prpl" -o "$work/libworkspace.so"
"$cli" build --level 2 --emit-c "$here/acp.prpl" -o "$work/acp.c"
cc -std=c11 -O2 -I. "$here/protocol.c" -lm -pthread -o prpl-chat
"$cli" build --level 2 --emit-c "$here/local/main.prpl" -o "$work/local.c"
cc -std=c11 -O2 -I. "$here/local/buffer.c" -lm -pthread -o prpl-local
cc -std=c11 -O2 -Wall -Wextra -Werror -I. -Ivt/include "$here/terminal.c" \
    -L. -Lvt/lib -lworkspace -lghostty-vt -lutil -Wl,-rpath,'$ORIGIN:$ORIGIN/vt/lib' -o prpl-workspace
./prpl-workspace --version
