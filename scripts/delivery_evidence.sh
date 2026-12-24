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
    if [[ ! -e "$work/identity.json" && ! -e "$work/gates" ]]; then
        python3 -B "$ROOT/scripts/qualification_identity.py" begin "$candidate" "$work" || return 1
    else
        python3 -B "$ROOT/scripts/qualification_identity.py" check "$candidate" "$work" || return 1
    fi
    "$@" || return 1
    check_candidate_identity "$candidate" || return 1
    [[ "$(delivery_revision)" == "$delivery_head" ]] || return 1
    python3 -B "$ROOT/scripts/qualification_identity.py" record "$candidate" "$work" "$stage" || return 1
    printf '%s %s %s\n' "$revision" "$PRPL_COMPILER_SHA256" "$stage" >> "$work/gates"
}

seal_delivery() {
    local revision
    local -a stages=(checkpoint catalog fuzz site differential examples editor browser standalone mutations)
    revision="$(delivery_revision)" || return 1
    [[ "$revision" == "$delivery_head" ]] || return 1
    check_candidate_identity "$candidate" || return 1
    for stage in "${stages[@]}"; do
        printf '%s %s %s\n' "$revision" "$PRPL_COMPILER_SHA256" "$stage"
    done | cmp - "$work/gates" || return 1
    python3 -B "$ROOT/scripts/qualification_identity.py" verify "$candidate" "$work" "${stages[@]}" || return 1
    cp "$work/identities.jsonl" "$work-qualified.jsonl" || return 1
    cp "$work/gates" "$work-qualified.txt"
}
