#!/usr/bin/env bash
# Each invocation owns both compiler builds and its unpublished archives.
open_package_workspace() {
    local destination="$1" parent
    parent="${destination:+$(dirname -- "$destination")}"
    mkdir -p -- "${parent:-$ROOT/target/delivery}"
    PACKAGE_WORK="$(mktemp -d -- "${parent:-$ROOT/target/delivery}/.prpl-package.XXXXXXXX")"
    BUILD_WORK="$PACKAGE_WORK"
    trap 'if [[ "$BUILD_WORK" != "$PACKAGE_WORK" ]]; then rm -rf -- "$BUILD_WORK"; fi; rm -rf -- "$PACKAGE_WORK"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    PACKAGE_WORK="$(realpath -- "$PACKAGE_WORK")"
    BUILD_WORK="$PACKAGE_WORK"
    # Keep final archives beside their destination for atomic rename.
    if [[ -w /dev/shm && -x /dev/shm ]] && ! findmnt -no OPTIONS -T /dev/shm | grep -qw noexec &&
        (( $(df -Pk /dev/shm | awk 'NR==2 {print $4}') >= 8388608 )); then
        BUILD_WORK="$(mktemp -d /dev/shm/prpl-build.XXXXXXXX)"
    fi
    OUT_DIR="$PACKAGE_WORK/assets"
    mkdir -m 755 -- "$OUT_DIR"
    if [[ -n "$destination" && -e "$destination" ]]; then
        [[ -d "$destination" && ! -L "$destination" && -z "$(ls -A -- "$destination")" ]] || {
            echo "Package destination must be absent or an empty directory: $destination" >&2
            return 1
        }
    fi
}

finish_package_workspace() {
    local destination="$1"
    if [[ -n "$destination" ]]; then
        # rename(2) refuses a nonempty destination, including a concurrent winner.
        python3 -c 'import os, sys; os.rename(sys.argv[1], sys.argv[2])' "$OUT_DIR" "$destination"
    fi
}
