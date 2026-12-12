#!/usr/bin/env bash
# Side-by-side parity test suite: prpl-jq vs /usr/bin/jq
set -uo pipefail

BIN="${1:-/tmp/prpl-jq}"
JQ="${JQ_BIN:-$(command -v jq)}"
if [[ ! -x "$BIN" ]]; then
  echo "ERROR: prpl-jq binary not found at $BIN" >&2
  exit 1
fi

TMP="$(mktemp -d /tmp/prpl-jq-parity.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

cat > "$TMP/events.ndjson" <<'EOF'
{"service":"checkout","level":"error","latency_ms":420,"meta":{"region":"eu"},"tags":[10,20,30]}
{"service":"checkout","level":"info","latency_ms":15,"meta":{"region":"us"},"tags":[5,15]}
{"service":"payments","level":"error","latency_ms":810,"meta":{"region":"eu"},"tags":[1,2,3,4]}
{"service":"ledger","level":"warn","latency_ms":300,"meta":{"region":"ap"},"tags":[7]}
EOF

PASS=0
FAIL=0

cmp_jq() {
  local name="$1"
  shift
  local jq_out="$TMP/jq.out"
  local pr_out="$TMP/pr.out"
  local jq_rc=0 pr_rc=0
  "$JQ" -c "$@" >"$jq_out" 2>/dev/null || jq_rc=$?
  "$BIN" -c "$@" >"$pr_out" 2>/dev/null || pr_rc=$?
  if [[ "$jq_rc" == "$pr_rc" ]] && diff -u "$jq_out" "$pr_out" >"$TMP/diff.out"; then
    echo "  [PASS] $name (rc=$pr_rc)"
    PASS=$((PASS + 1))
  else
    echo "  [FAIL] $name (jq_rc=$jq_rc prpl_rc=$pr_rc)"
    head -n 20 "$TMP/diff.out" || true
    FAIL=$((FAIL + 1))
  fi
}

echo "=== prpl-jq vs jq parity suite ($BIN vs $JQ) ==="
cmp_jq "01: field extraction .service" '.service' "$TMP/events.ndjson"
cmp_jq "02: raw output -r .service" -r '.service' "$TMP/events.ndjson"
cmp_jq "03: nested dotted path .meta.region" '.meta.region' "$TMP/events.ndjson"
cmp_jq "04: array index .tags[0]" '.tags[0]' "$TMP/events.ndjson"
cmp_jq "05: negative array index .tags[-1]" '.tags[-1]' "$TMP/events.ndjson"
cmp_jq "06: array fan-out .tags | .[]" '.tags | .[]' "$TMP/events.ndjson"
cmp_jq "07: select equality" 'select(.level == "error") | .service' "$TMP/events.ndjson"
cmp_jq "08: select numeric >" 'select(.latency_ms > 350) | .latency_ms' "$TMP/events.ndjson"
cmp_jq "09: select compound and" 'select(.level == "error" and .latency_ms > 500) | .service' "$TMP/events.ndjson"
cmp_jq "10: select compound or" 'select(.service == "ledger" or .latency_ms > 800) | .service' "$TMP/events.ndjson"
cmp_jq "11: keys sorted" 'keys' "$TMP/events.ndjson"
cmp_jq "12: length on array" '.tags | length' "$TMP/events.ndjson"
cmp_jq "13: has(\"meta\")" 'has("meta")' "$TMP/events.ndjson"
cmp_jq "14: has(\"missing\")" 'has("missing")' "$TMP/events.ndjson"
cmp_jq "15: reverse array" '.tags | reverse' "$TMP/events.ndjson"
cmp_jq "16: add sum numeric array" '.tags | add' "$TMP/events.ndjson"
cmp_jq "17: slurp -s | length" -s 'length' "$TMP/events.ndjson"
cmp_jq "18: slurp -s | map(.service)" -s 'map(.service)' "$TMP/events.ndjson"
cmp_jq "19: null input -n ." -n '.'
cmp_jq "20: multi-stage pipe select | .tags | add" 'select(.level == "error") | .tags | add' "$TMP/events.ndjson"

echo "=== SUMMARY: ${PASS} passed, ${FAIL} failed ==="
[[ "$FAIL" -eq 0 ]]
