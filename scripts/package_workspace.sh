#!/usr/bin/env bash
# Each invocation owns both compiler builds and its unpublished archives.
open_package_workspace() {
    local destination="$1" parent
    parent="${destination:+$(dirname -- "$destination")}"
    mkdir -p -- "${parent:-$ROOT/target/delivery}"
    PACKAGE_WORK="$(mktemp -d -- "${parent:-$ROOT/target/delivery}/.prpl-package.XXXXXXXX")"
    trap 'rm -rf -- "$PACKAGE_WORK"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    PACKAGE_WORK="$(realpath -- "$PACKAGE_WORK")"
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
