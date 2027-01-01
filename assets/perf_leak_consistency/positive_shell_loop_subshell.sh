#!/usr/bin/env bash
# Positive fixture: subshell inside [[ ... ]] conditional in a piped-done shell loop.
collect_pts_targets() {
  for fd in /proc/[0-9]*/fd/*; do
    if [[ $(readlink "$fd") == *"/dev/pts/"* ]]; then
      printf '%s\n' "$fd"
    fi
  done | sort -u
}
