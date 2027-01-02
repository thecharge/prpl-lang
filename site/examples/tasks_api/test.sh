#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
PRPL="${PRPL:-$DIR/../../target/release/prpl}"
BASE_URL="${BASE_URL:-http://${TASKS_LISTEN:-127.0.0.1:8090}}"
if [ -z "${TASKS_API_TOKEN:-}" ]; then
    echo "error: TASKS_API_TOKEN must be set to match the running server" >&2
    exit 1
fi
TOKEN="$TASKS_API_TOKEN"

if [ -x "$PRPL" ]; then
    echo "==> Unit tests (VM)"
    "$PRPL" test --vm "$DIR/tasks_api_test.prpl"
fi

echo "==> Live HTTP checks against $BASE_URL"
call() {
    local label="$1" expected="$2" reply status
    shift 2
    echo "--- $label ---"
    reply=$(curl -sS --max-time 10 -w "\nHTTP %{http_code}" "$@")
    printf '%s\n' "$reply"
    status=${reply##*HTTP }
    if [[ "$status" != "$expected" ]]; then
        echo "Expected HTTP $expected, received $status" >&2
        return 1
    fi
}

call "GET /health" 200 "$BASE_URL/health"
call "GET /metrics (initial)" 200 "$BASE_URL/metrics"
call "GET /api/v1/tasks" 401 "$BASE_URL/api/v1/tasks"
call "POST /api/v1/tasks invalid priority" 400 \
    -X POST "$BASE_URL/api/v1/tasks" \
    -H "Authorization: Bearer $TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"title":"bad","priority":99}'
call "POST /api/v1/tasks valid" 201 \
    -X POST "$BASE_URL/api/v1/tasks" \
    -H "Authorization: Bearer $TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"title":"Ship PRPL observability","priority":5}'
call "GET /api/v1/tasks/1 cached read" 200 \
    "$BASE_URL/api/v1/tasks/1" \
    -H "Authorization: Bearer $TOKEN"
call "GET /api/v1/tasks?page=1&limit=10" 200 \
    "$BASE_URL/api/v1/tasks?page=1&limit=10" \
    -H "Authorization: Bearer $TOKEN"
call "PUT /api/v1/tasks/1 update" 200 \
    -X PUT "$BASE_URL/api/v1/tasks/1" \
    -H "Authorization: Bearer $TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"title":"Shipped PRPL observability","done":true,"priority":4}'
call "GET /metrics (final)" 200 "$BASE_URL/metrics"
