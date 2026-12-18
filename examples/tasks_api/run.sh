#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
BIN="${BIN:-$DIR/../../target/tasks_api}"

if [ ! -x "$BIN" ]; then
    "$DIR/build.sh"
fi

export PRPL_OTEL_MODE="${PRPL_OTEL_MODE:-stream}"
export TASKS_LISTEN="${TASKS_LISTEN:-127.0.0.1:8090}"
export TASKS_API_TOKEN="${TASKS_API_TOKEN:-secret123}"
export TASKS_DATA_FILE="${TASKS_DATA_FILE:-$DIR/tasks_data.json}"

exec "$BIN"
