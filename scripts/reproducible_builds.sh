#!/usr/bin/env bash
# The caller owns PACKAGE_WORK and removes it only after both workers exit.
release_cli_cache_key() {
    (
        sha256sum -- "$ROOT/Cargo.toml" "$ROOT/Cargo.lock" "$ROOT/scripts/build_release_cli.sh" "$ROOT/scripts/release_toolchain.sh"
        git -C "$ROOT" ls-tree -r HEAD -- crates/
    ) | sha256sum | awk '{print $1}'
}

build_release_pair() {
    local left="$1" right="$2" first second result=0
    mkdir -m 700 -- "$left" "$right" || return 1
    local key cache_dir cached_bin cached_sha
    key="$(release_cli_cache_key)"
    cache_dir="$ROOT/target/qualification/cli-cache/$key"
    cached_bin="$cache_dir/prpl"
    cached_sha="$cache_dir/prpl.sha256"
    if [[ -x "$cached_bin" && -f "$cached_sha" ]] && [[ "$(sha256sum -- "$cached_bin" | awk '{print $1}')" == "$(cat "$cached_sha")" ]]; then
        echo "==> Reusing bit-for-bit verified release CLI cache ($key)"
        mkdir -p "$left/release" "$right/release"
        cp -p "$cached_bin" "$left/release/prpl"
        cp -p "$cached_bin" "$right/release/prpl"
        return 0
    fi
    echo "==> Starting independent release builds 1 and 2 concurrently"
    build_clean_release "$left" &
    first=$!
    build_clean_release "$right" &
    second=$!
    wait "$first" || result=$?
    wait "$second" || result=$?
    if [[ "$result" -eq 0 ]] && cmp -s -- "$left/release/prpl" "$right/release/prpl"; then
        mkdir -p "$cache_dir"
        cp -p "$left/release/prpl" "$cached_bin.tmp"
        mv "$cached_bin.tmp" "$cached_bin"
        sha256sum -- "$cached_bin" | awk '{print $1}' > "$cached_sha"
    fi
    return "$result"
}

compare_release_pair() {
    local first second
    first="$(sha256sum -- "$1")" || return 1
    second="$(sha256sum -- "$2")" || return 1
    printf 'Release build 1: %s\nRelease build 2: %s\n' "$first" "$second"
    if [[ "${first%% *}" != "${second%% *}" ]] || ! cmp -s -- "$1" "$2"; then
        echo "Independent release builds produced different binaries" >&2
        return 1
    fi
}
