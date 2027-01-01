#!/usr/bin/env bash
# Unified 5-suite PRPL gauntlet runner with per-run receipt isolation and schema validation.
set -euo pipefail
cd "$(dirname "$0")/.."

router_json="benchmarks/router/routers.json"
run_dir=""
run_id=""
compiler_sha256_override=""
validate_only=0
summary_only=0

require_arg_value() {
    if [[ "$2" -lt 2 ]]; then
        echo "error: $1 requires a value" >&2
        exit 2
    fi
}

parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --router-json)
                require_arg_value "$1" "$#"
                router_json="$2"
                shift 2
                ;;
            --run-dir)
                require_arg_value "$1" "$#"
                run_dir="$2"
                shift 2
                ;;
            --run-id)
                require_arg_value "$1" "$#"
                run_id="$2"
                shift 2
                ;;
            --compiler-sha256)
                require_arg_value "$1" "$#"
                compiler_sha256_override="$2"
                shift 2
                ;;
            --validate-only)
                validate_only=1
                shift
                ;;
            --summary-only)
                summary_only=1
                shift
                ;;
            *)
                echo "usage: $0 [--run-dir <dir>] [--run-id <id>] [--router-json <path>] [--compiler-sha256 <hex>] [--validate-only] [--summary-only]" >&2
                exit 2
                ;;
        esac
    done
}

parse_args "$@"

validate_router_json() {
    python3 -B - "$router_json" <<'PY'
import json
import math
import sys
from pathlib import Path

path = Path(sys.argv[1])
if not path.is_file():
    sys.exit(f"error: router JSON not found: {path}")
try:
    data = json.loads(path.read_text(encoding="utf-8"))
except json.JSONDecodeError as exc:
    sys.exit(f"error: invalid router JSON in {path}: {exc}")

if not isinstance(data, dict):
    sys.exit(f"error: router JSON root must be an object in {path}")
results = data.get("results")
if not isinstance(results, list) or not results:
    sys.exit(f"error: router JSON 'results' must be a non-empty list in {path}")

prpl_rows = []
seen_modes = set()
duplicates = []
for idx, row in enumerate(results):
    if not isinstance(row, dict):
        sys.exit(f"error: router JSON results[{idx}] must be an object in {path}")
    name = row.get("name")
    rps = row.get("rps")
    if not isinstance(name, str) or not name.strip():
        sys.exit(f"error: router JSON results[{idx}].name must be a non-empty string in {path}")
    if isinstance(rps, bool) or not isinstance(rps, (int, float)) or not math.isfinite(rps) or rps < 0:
        sys.exit(f"error: router JSON results[{idx}].rps must be a non-negative finite number in {path}")
    if name.startswith("PRPL"):
        if name in seen_modes:
            duplicates.append(name)
        seen_modes.add(name)
        prpl_rows.append(row)

if not prpl_rows:
    sys.exit(f"error: router JSON contains 0 PRPL rows in {path}")
if duplicates:
    dup_list = ", ".join(sorted(set(duplicates)))
    sys.exit(f"error: router JSON contains duplicate PRPL mode names ({dup_list}) in {path}")
PY
}

# Validate router JSON schema upfront before launching any suite workers.
validate_router_json

if [[ "$validate_only" -eq 1 ]]; then
    exit 0
fi

compiler=${PRPL:-target/release/prpl}
if [[ "$summary_only" -eq 0 ]]; then
    if [[ ! -x "$compiler" ]]; then
        echo "error: release compiler not found at $compiler" >&2
        exit 1
    fi
fi

if [[ -n "$compiler_sha256_override" ]]; then
    compiler_sha256="$compiler_sha256_override"
else
    if [[ ! -f "$compiler" ]]; then
        echo "error: compiler binary not found at $compiler" >&2
        exit 1
    fi
    compiler_sha256=$(python3 -B - "$compiler" <<'PY'
import hashlib, pathlib, sys
print(hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest())
PY
)
fi

if [[ -z "$run_dir" ]]; then
    if [[ "$summary_only" -eq 1 ]]; then
        echo "error: --summary-only requires --run-dir" >&2
        exit 2
    fi
    mkdir -p target
    run_dir=$(mktemp -d target/gauntlet.XXXXXXXX)
else
    mkdir -p "$run_dir"
fi
run_dir=$(python3 -B - "$run_dir" <<'PY'
import pathlib, sys
print(pathlib.Path(sys.argv[1]).resolve())
PY
)

if [[ -z "$run_id" ]]; then
    run_id=$(python3 -B - <<'PY'
from datetime import datetime, timezone
import secrets
ts = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
print(f"gauntlet-{ts}-{secrets.token_hex(4)}")
PY
)
fi

if [[ "$summary_only" -eq 0 ]]; then
    echo "Gauntlet run_id=$run_id compiler_sha256=$compiler_sha256 run_dir=$run_dir"
    python3 -B - "$run_dir" "$run_id" "$compiler" "$compiler_sha256" <<'PY'
from datetime import datetime, timezone
import json, pathlib, sys

run_dir, run_id, compiler, sha = sys.argv[1:5]
meta = {
    "run_id": run_id,
    "compiler": str(pathlib.Path(compiler).resolve()),
    "compiler_sha256": sha,
    "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
}
(pathlib.Path(run_dir) / "run.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
PY

    export PRPL="$compiler"
    export PRPL_GAUNTLET_RUN_DIR="$run_dir"
    export PRPL_GAUNTLET_RUN_ID="$run_id"
    export PRPL_GAUNTLET_COMPILER_SHA256="$compiler_sha256"

    echo "=== [1/5] Suite 1: vector_db (HNSW SQ8 kernel check + unit tests) ==="
    "$compiler" check examples/vector_db/server/mini_qdrant_server.prpl
    "$compiler" test examples/vector_db/kernel/hnsw_sq8.prpl
    python3 -B - "$run_dir" "$run_id" "$compiler_sha256" <<'PY'
import json, pathlib, sys

run_dir, run_id, sha = sys.argv[1:4]
receipt = {
    "suite": "vector_db",
    "run_id": run_id,
    "compiler_sha256": sha,
    "check_passed": True,
    "test_passed": True,
}
(pathlib.Path(run_dir) / "vector_db.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
PY

    echo "=== [2/5] Suite 2: gateway (HTTP Router + live TCP failover + circuit breaker + ASan/UBSan) ==="
    ./benchmarks/gateway/run.sh

    echo "=== [3/5] Suite 3: redis_lite (TCP RESP2 + multi-client PUB/SUB + ASan/UBSan) ==="
    ./benchmarks/redis_lite/run.sh --out "$run_dir/redis_lite.json"

    echo "=== [4/5] Suite 4: etl_1brc (10M-row streaming ETL + ASan/UBSan checksum) ==="
    ./benchmarks/etl_1brc/run.sh

    echo "=== [5/5] Suite 5: wasm_edge (100-request WASM + native C11 ASan/UBSan parity) ==="
    ./benchmarks/wasm_edge/run.sh
fi

echo ""
echo "=== UNIFIED 5-SUITE GAUNTLET SUMMARY (FRESH RUN RECEIPTS) ==="
python3 -B - "$run_dir" "$compiler_sha256" "$router_json" "$run_id" <<'PY'
import json
import math
import sys
from pathlib import Path

run_dir = Path(sys.argv[1])
expected_sha = sys.argv[2]
router_path = Path(sys.argv[3])
expected_run_id = sys.argv[4]
root = Path(".")

run_meta_path = run_dir / "run.json"
if run_meta_path.is_file():
    run_meta = json.loads(run_meta_path.read_text(encoding="utf-8"))
    if run_meta.get("run_id"):
        expected_run_id = run_meta["run_id"]


def load_fresh_receipt(filename: str) -> dict:
    path = run_dir / filename
    if not path.is_file():
        sys.exit(f"error: missing fresh gauntlet receipt: {path}")
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        sys.exit(f"error: invalid JSON in gauntlet receipt {path}: {exc}")
    if not isinstance(data, dict):
        sys.exit(f"error: gauntlet receipt must be a JSON object: {path}")
    actual_sha = data.get("compiler_sha256")
    if actual_sha != expected_sha:
        sys.exit(
            f"error: compiler_sha256 mismatch in {path}: expected {expected_sha}, got {actual_sha}"
        )
    actual_run_id = data.get("run_id")
    if expected_run_id and actual_run_id is not None and actual_run_id != expected_run_id:
        sys.exit(
            f"error: run_id mismatch in {path}: expected {expected_run_id}, got {actual_run_id}"
        )
    return data


def load_router_prpl_rows(path: Path) -> list[dict]:
    data = json.loads(path.read_text(encoding="utf-8"))
    results = data.get("results")
    if not isinstance(results, list) or not results:
        sys.exit(f"error: router JSON 'results' must be a non-empty list in {path}")
    prpl_rows = []
    seen = set()
    for row in results:
        if not isinstance(row, dict):
            sys.exit(f"error: invalid router row in {path}")
        name = row.get("name")
        rps = row.get("rps")
        if not isinstance(name, str) or not name.strip():
            sys.exit(f"error: invalid router row name in {path}")
        if isinstance(rps, bool) or not isinstance(rps, (int, float)) or not math.isfinite(rps) or rps < 0:
            sys.exit(f"error: invalid router row rps in {path}")
        if name.startswith("PRPL"):
            if name in seen:
                sys.exit(f"error: duplicate PRPL mode name '{name}' in {path}")
            seen.add(name)
            prpl_rows.append(row)
    if not prpl_rows:
        sys.exit(f"error: router JSON contains 0 PRPL rows in {path}")
    return prpl_rows


vdb = load_fresh_receipt("vector_db.json")
gw = load_fresh_receipt("gateway.json")
rd = load_fresh_receipt("redis_lite.json")
etl_receipt = load_fresh_receipt("etl.json")
edge = load_fresh_receipt("edge.json")

etl_rows = [r for r in etl_receipt.get("results", []) if r.get("rows") == 10000000]
if not etl_rows:
    sys.exit(f"error: missing 10M-row ETL result in {run_dir / 'etl.json'}")
etl = etl_rows[-1]

wasm_rows = [r for r in edge.get("results", []) if r.get("name") == "Browser WASM VM"]
if len(wasm_rows) != 1:
    sys.exit(f"error: expected 1 Browser WASM VM row in {run_dir / 'edge.json'}, got {len(wasm_rows)}")
wasm = wasm_rows[0]

print(f"Run ID: {expected_run_id} | Compiler SHA-256: {expected_sha}")
print(f"Receipt dir: {run_dir}")
print(f"Suite 1 (vector_db check+test): check={vdb.get('check_passed')} test={vdb.get('test_passed')}")
print(f"Suite 2 (gateway failover):     {gw['rps']:.2f} RPS | failover {gw['failoverMs']:.2f} ms | drops {gw['droppedDuringFailover']} | recovered {gw['recoveredToPrimary']} | RSS {gw['peakKiB']/1024:.2f} MiB")
print(f"Suite 3 (redis_lite TCP RESP):  {rd['rps']:.2f} cmd/s ({rd['clients']} clients, {rd['commands']} cmds) | PUB/SUB {rd['pubsubVerified']} | RSS {rd['peakKiB']/1024:.2f} MiB")
print(f"Suite 4 (etl_1brc 10M rows):    {etl['seconds']:.2f} s | RSS {etl['peakKiB']/1024:.2f} MiB")
print(f"Suite 5 (wasm_edge):            {wasm['requests']} requests | {wasm['warmPages']} -> {wasm['finalPages']} pages")

print("")
print("=== HISTORICAL BASELINE COMPARISONS (checked-in repo snapshots, not measured in this run) ===")
v_runs = json.loads((root / "benchmarks/vector_db/results/dbpedia-100k/scaled/prpl-rest-sq8-m64-ef512.json").read_text(encoding="utf-8"))
q_runs = json.loads((root / "benchmarks/vector_db/results/dbpedia-100k/scaled/qdrant-rest-sq8-m64-ef512.json").read_text(encoding="utf-8"))
vs, = [r for r in v_runs if r["ef"] == 64 and r["parallel"] == 1]
vp, = [r for r in v_runs if r["ef"] == 64 and r["parallel"] == 100]
qs, = [r for r in q_runs if r["ef"] == 64 and r["parallel"] == 1]
qp, = [r for r in q_runs if r["ef"] == 64 and r["parallel"] == 100]
print(f"[historical] vector_db 100K ef=64: PRPL {vs['rps']:.2f} serial / {vp['rps']:.2f} parallel RPS | Recall@10 {vs['recall']*100:.3f}% | RSS {vs['peakKiB']/1024:.2f} MiB | Upload {vs['upload']:.2f}s | Import {vs['uploadAndIndex']:.2f}s")
print(f"[historical] vs Qdrant 1.16.0:     Qdrant {qs['rps']:.2f} serial / {qp['rps']:.2f} parallel RPS | Recall@10 {qs['recall']*100:.3f}% | RSS {qs['peakKiB']/1024:.2f} MiB | Upload {qs['upload']:.2f}s | Import {qs['uploadAndIndex']:.2f}s")

for prpl_r in load_router_prpl_rows(router_path):
    print(f"[historical] Built-in http.Router ({prpl_r['name']}): {prpl_r['rps']:,.2f} RPS")
PY
