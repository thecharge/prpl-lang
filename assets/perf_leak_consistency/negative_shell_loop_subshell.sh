#!/usr/bin/env bash
# Negative fixture: pure shell built-in loop with piped done; subshell runs once after loop.
collect_pts_targets_fast() {
  local base
  for fd in /proc/[0-9]*/fd/*; do
    base="${fd##*/}"
    [[ -n "$base" ]] && printf '%s\n' "$base"
  done | sort -u
  local summary
  summary="$(uname -s)"
  printf '%s\n' "$summary"
}
