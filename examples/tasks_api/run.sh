#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
BIN="${BIN:-$DIR/../../target/tasks_api}"

if [ ! -x "$BIN" ]; then
    "$DIR/build.sh"
fi

export PRPL_OTEL_MODE="${PRPL_OTEL_MODE:-stream}"
export TASKS_LISTEN="${TASKS_LISTEN:-127.0.0.1:8090}"
if [ -z "${TASKS_API_TOKEN:-}" ]; then
    echo "error: TASKS_API_TOKEN must be set (for example: export TASKS_API_TOKEN=\"\$(openssl rand -hex 16)\")" >&2
    exit 1
fi
export TASKS_API_TOKEN
export TASKS_DB_PATH="${TASKS_DB_PATH:-${TASKS_DATA_FILE:-}}"

exec "$BIN"
