#!/usr/bin/env bash
# Shared by distribution packaging and the offline Linux install check.
pack_cli_archive() {
  local bin_path="$1"
  local stage_root="$2"
  local archive_path="$3"
  local stage="$stage_root/prpl-v${VERSION}"
  mkdir -p "$stage/man"
  cp "$bin_path" "$stage/prpl"
  run_release_compiler "$bin_path" build --level 3 "$ROOT/examples/prpl_jq/main.prpl" -o "$stage/prpl-jq" &
  local pid_jq=$!
  run_release_compiler "$bin_path" build --level 3 "$ROOT/benchmarks/grep_rg/prpl_grep.prpl" -o "$stage/prpl-grep" &
  local pid_grep=$!
  run_release_compiler "$bin_path" build --level 3 "$ROOT/examples/prpl_task/main.prpl" -o "$stage/prpl-task" &
  local pid_task=$!
  local rc=0
  wait "$pid_jq" || rc=$?
  wait "$pid_grep" || rc=$?
  wait "$pid_task" || rc=$?
  if [ "$rc" -ne 0 ]; then
    return "$rc"
  fi
  rm -f "$stage"/*.capabilities.json
  chmod 0755 "$stage/prpl-jq" "$stage/prpl-grep" "$stage/prpl-task"
  chmod 0755 "$stage/prpl"
  cp "$OUT_DIR/prpl.1" "$stage/man/prpl.1"
  cp "$ROOT/LICENSE" "$stage/LICENSE"
  cp "$ROOT/crates/prpl-backend-c11/vendor/libyaml/License" "$stage/libyaml-LICENSE"
  cp "$ROOT/crates/prpl-stdlib/src/iso/UNICODE-LICENSE" "$stage/UNICODE-LICENSE"
  cp "$ROOT/scripts/install.sh" "$stage/install.sh"
  cp "$ROOT/site/benchmarks/vector_db.zip" "$stage/vector_db.zip"
  cp "$ROOT/site/benchmarks/gateway.zip" "$stage/gateway.zip"
  cp "$ROOT/site/benchmarks/peripherals.zip" "$stage/peripherals.zip"
  chmod 0755 "$stage/install.sh"
  tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
      -C "$stage_root" -cf - "prpl-v${VERSION}" | gzip -n > "$archive_path"
}
