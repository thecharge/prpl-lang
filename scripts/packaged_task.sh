#!/usr/bin/env bash
# Attach child tasks to their calling release span, or record a standalone report.
set -euo pipefail
packaged_task() {
    local trace=()
    if [[ -n "${PRPL_TASK_TRACE_DIR:-}" ]]; then
        trace=(--span-dir "$PRPL_TASK_TRACE_DIR" --trace-id "$PRPL_TASK_TRACE_ID" --parent-id "$PRPL_TASK_PARENT")
    elif [[ -n "${PRPL_RELEASE_EVIDENCE:-}" ]]; then
        trace=(--report "$PRPL_RELEASE_EVIDENCE/$1.jsonl")
    fi
    "$(dirname "$PRPL_BIN")/prpl-task" "${trace[@]}" "$1"
}

packaged_task "$1"
