#!/usr/bin/env bash
# Unified 5-suite PRPL alpha.5 gauntlet runner.
set -euo pipefail
cd "$(dirname "$0")/.."

compiler=${PRPL:-target/release/prpl}
if [[ ! -x "$compiler" ]]; then
    echo "error: release compiler not found at $compiler" >&2
    exit 1
fi

echo "=== [1/5] Suite 1: vector_db (HNSW SQ8 kernel + verified 100K DBpedia scoreboard) ==="
"$compiler" check examples/vector_db/server/mini_qdrant_server.prpl
"$compiler" test examples/vector_db/kernel/hnsw_sq8.prpl

echo "=== [2/5] Suite 2: gateway (HTTP Router + live TCP failover + circuit breaker + ASan/UBSan) ==="
PRPL="$compiler" ./benchmarks/gateway/run.sh

echo "=== [3/5] Suite 3: redis_lite (TCP RESP2 + multi-client PUB/SUB + ASan/UBSan) ==="
PRPL="$compiler" ./benchmarks/redis_lite/run.sh

echo "=== [4/5] Suite 4: etl_1brc (10M-row streaming ETL + ASan/UBSan checksum) ==="
PRPL="$compiler" ./benchmarks/etl_1brc/run.sh

echo "=== [5/5] Suite 5: wasm_edge (100-request WASM + native C11 ASan/UBSan parity) ==="
PRPL="$compiler" ./benchmarks/wasm_edge/run.sh

echo ""
echo "=== UNIFIED 5-SUITE GAUNTLET SUMMARY ==="
python3 -B - <<'PY'
import json
from pathlib import Path

root = Path(".")
v_runs = json.loads((root / "benchmarks/vector_db/results/dbpedia-100k/scaled/prpl-rest-sq8-m64-ef512.json").read_text())
q_runs = json.loads((root / "benchmarks/vector_db/results/dbpedia-100k/scaled/qdrant-rest-sq8-m64-ef512.json").read_text())
vs, = [r for r in v_runs if r["ef"] == 64 and r["parallel"] == 1]
vp, = [r for r in v_runs if r["ef"] == 64 and r["parallel"] == 100]
qs, = [r for r in q_runs if r["ef"] == 64 and r["parallel"] == 1]
qp, = [r for r in q_runs if r["ef"] == 64 and r["parallel"] == 100]
gw = json.loads((root / "benchmarks/gateway/gateway.json").read_text())
rd = json.loads((root / "benchmarks/redis_lite/redis_lite.json").read_text())
etl = [r for r in json.loads((root / "benchmarks/etl_1brc/etl.json").read_text()) if r["rows"] == 10000000][-1]
edge = json.loads((root / "benchmarks/wasm_edge/edge.json").read_text())
wasm, = [r for r in edge["results"] if r["name"] == "Browser WASM VM"]
router = json.loads((root / "benchmarks/router/routers.json").read_text())
prpl_r, = [r for r in router["results"] if r["name"].startswith("PRPL")]

print(f"Suite 1 (vector_db 100K ef=64): PRPL {vs['rps']:.2f} serial / {vp['rps']:.2f} parallel RPS | Recall@10 {vs['recall']*100:.3f}% | RSS {vs['peakKiB']/1024:.2f} MiB | Upload {vs['upload']:.2f}s | Import {vs['uploadAndIndex']:.2f}s")
print(f"  vs Qdrant 1.16.0 (ef=64):     Qdrant {qs['rps']:.2f} serial / {qp['rps']:.2f} parallel RPS | Recall@10 {qs['recall']*100:.3f}% | RSS {qs['peakKiB']/1024:.2f} MiB | Upload {qs['upload']:.2f}s | Import {qs['uploadAndIndex']:.2f}s")
print(f"Suite 2 (gateway failover):     {gw['rps']:.2f} RPS | failover {gw['failoverMs']:.2f} ms | drops {gw['droppedDuringFailover']} | recovered {gw['recoveredToPrimary']} | RSS {gw['peakKiB']/1024:.2f} MiB")
print(f"Suite 3 (redis_lite TCP RESP):  {rd['rps']:.2f} cmd/s ({rd['clients']} clients, {rd['commands']} cmds) | PUB/SUB {rd['pubsubVerified']} | RSS {rd['peakKiB']/1024:.2f} MiB")
print(f"Suite 4 (etl_1brc 10M rows):    {etl['seconds']:.2f} s | RSS {etl['peakKiB']/1024:.2f} MiB")
print(f"Suite 5 (wasm_edge):            {wasm['requests']} requests | {wasm['warmPages']} -> {wasm['finalPages']} pages")
print(f"Built-in http.Router:           {prpl_r['rps']:,.2f} RPS")
PY
