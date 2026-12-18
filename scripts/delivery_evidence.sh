#!/usr/bin/env bash
# The caller creates a private directory for this invocation. Never resume a partial run.
delivery_revision() {
    local status
    status="$(git status --porcelain --untracked-files=all)" || return 1
    [[ -z "$status" ]] || { echo "Delivery requires a clean working tree." >&2; return 1; }
    git rev-parse --verify HEAD
}

record_gate() {
    local stage="$1" revision
    shift
    revision="$(delivery_revision)" || return 1
    [[ "$revision" == "$delivery_head" ]] || return 1
    check_candidate_identity "$candidate" || return 1
    "$@" || return 1
    check_candidate_identity "$candidate" || return 1
    printf '%s %s %s\n' "$revision" "$PRPL_COMPILER_SHA256" "$stage" >> "$work/gates"
}

seal_delivery() {
    local revision
    revision="$(delivery_revision)" || return 1
    [[ "$revision" == "$delivery_head" ]] || return 1
    check_candidate_identity "$candidate" || return 1
    for stage in checkpoint catalog fuzz site differential examples editor browser standalone mutations; do
        printf '%s %s %s\n' "$revision" "$PRPL_COMPILER_SHA256" "$stage"
    done | cmp - "$work/gates" || return 1
    cp "$work/gates" "$work-qualified.txt"
}
