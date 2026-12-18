#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
PRPL="${PRPL:-$DIR/../../target/release/prpl}"
BASE_URL="${BASE_URL:-http://${TASKS_LISTEN:-127.0.0.1:8090}}"
TOKEN="${TASKS_API_TOKEN:-secret123}"

if [ -x "$PRPL" ]; then
    echo "==> Unit tests (VM)"
    "$PRPL" test --vm "$DIR/tasks_api_test.prpl"
fi

echo "==> Live HTTP checks against $BASE_URL"
call() {
    local label="$1"
    shift
    echo "--- $label ---"
    curl -sS -w "\nHTTP %{http_code}\n" "$@"
}

call "GET /health" "$BASE_URL/health"
call "GET /metrics (initial)" "$BASE_URL/metrics"
call "GET /api/v1/tasks (expect 401)" "$BASE_URL/api/v1/tasks"
call "POST /api/v1/tasks invalid priority (expect 400)" \
    -X POST "$BASE_URL/api/v1/tasks" \
    -H "Authorization: Bearer $TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"title":"bad","priority":99}'
call "POST /api/v1/tasks valid (expect 201)" \
    -X POST "$BASE_URL/api/v1/tasks" \
    -H "Authorization: Bearer $TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"title":"Ship PRPL observability","priority":5}'
call "GET /api/v1/tasks/1 cached read (expect 200)" \
    "$BASE_URL/api/v1/tasks/1" \
    -H "Authorization: Bearer $TOKEN"
call "GET /api/v1/tasks?page=1&limit=10 (expect 200)" \
    "$BASE_URL/api/v1/tasks?page=1&limit=10" \
    -H "Authorization: Bearer $TOKEN"
call "PUT /api/v1/tasks/1 update (expect 200)" \
    -X PUT "$BASE_URL/api/v1/tasks/1" \
    -H "Authorization: Bearer $TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"title":"Shipped PRPL observability","done":true,"priority":4}'
call "GET /metrics (final)" "$BASE_URL/metrics"
