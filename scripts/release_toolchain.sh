#!/usr/bin/env bash
# Linux release tools come from the maintainer's installation or system directories.
release_tool_path() {
    printf '%s\n' "$HOME/.cargo/bin:$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin"
}

run_release_compiler() {
    env -i HOME="$HOME" PATH="$(release_tool_path)" TZ=UTC \
        SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH" PRPL_NO_CACHE=1 "$@"
}

check_release_compiler_environment() {
    local key
    while IFS= read -r key; do
        case "$key" in
            RUSTC|RUSTC_*|RUSTDOC|RUSTDOCFLAGS|RUSTFLAGS|RUSTUP_HOME|RUSTUP_TOOLCHAIN|CARGO_HOME|CARGO_BUILD_RUST*|CARGO_ENCODED_*FLAGS|CARGO_TARGET_*_LINKER|CARGO_TARGET_*_RUSTFLAGS|CC|CC_*|CXX|CXX_*|*_CC|*_CXX|GCC_EXEC_PREFIX|COMPILER_PATH)
                if [[ -n "${!key}" ]]; then
                    printf 'Release toolchain override rejected: %s\n' "$key" >&2
                    return 1
                fi
                ;;
        esac
    done < <(compgen -e)
}

# A packaged build supplies an independent digest. Local builds pin the first observation.
check_candidate_identity() {
    local candidate="$1" digest
    if [[ -L "$candidate" || ! -f "$candidate" || ! -x "$candidate" ]]; then
        printf 'Expected a regular compiler executable: %s\n' "$candidate" >&2
        return 1
    fi
    digest="$(sha256sum -- "$candidate")" || return 1
    digest="${digest%% *}"
    if [[ "${PRPL_COMPILER_SHA256-$digest}" != "$digest" ]]; then
        printf 'Compiler identity changed: %s\n' "$candidate" >&2
        return 1
    fi
    export PRPL_COMPILER_SHA256="$digest"
    printf 'Compiler SHA-256 %s  %s\n' "$digest" "$candidate"
}
