#!/usr/bin/env bash
# Run the AMD device compiler outside the installed PRPL toolchain.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -x /usr/lib/llvm-18/bin/clang++ ]]; then
    export PATH="/usr/lib/llvm-18/bin:$PATH"
fi
if ! command -v clang++ >/dev/null || ! command -v llvm-readobj >/dev/null || ! command -v ld.lld >/dev/null; then
    # The Ubuntu qualification host has LLVM and libclang-cpp runtime libraries.
    # apt checks the archives against its signed package index. Do not install system packages.
    tools=$(mktemp -d "${TMPDIR:-$PWD/target}/hip-tools.XXXXXXXX")
    trap 'rm -rf -- "$tools"' EXIT
    (
        cd "$tools"
        apt-get download clang-18 libclang-common-18-dev lld-18 llvm-18
        for archive in *.deb; do
            dpkg-deb --extract "$archive" local
        done
    )
    export PATH="$tools/local/usr/lib/llvm-18/bin:$PATH"
fi
clang++ --version
ld.lld --version
python3 -B tests/hooks/test_hip_artifacts.py "$1" -v
