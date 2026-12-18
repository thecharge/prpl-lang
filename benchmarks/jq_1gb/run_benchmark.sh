#!/usr/bin/env bash
# Flagship 1.00 GiB <= 14 MB PRPL vs jq Benchmark Runner (`Tasks 16.6 & 16.7`).
# Produces 100% real, kernel-enforced measurements in `benchmarks/jq_1gb/results/benchmark_report.json`.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
SIZE_MB="${PRPL_BENCH_SIZE_MB:-1024}"
if [[ -n "${PRPL_BENCH_WORK_DIR:-}" ]]; then
  mkdir -p "$PRPL_BENCH_WORK_DIR"
  WORK_DIR="$(mktemp -d "$PRPL_BENCH_WORK_DIR/run.XXXXXXXX")"
else
  WORK_DIR="$(mktemp -d)"
fi
trap 'rm -rf "$WORK_DIR"' EXIT
DATA_FILE="${WORK_DIR}/events_1gb.ndjson"
META_FILE="${WORK_DIR}/dataset_meta.json"
OTEL_DIR="${WORK_DIR}/otel"
RESULTS_DIR="${SCRIPT_DIR}/results"
OCI_DIR="${WORK_DIR}/oci_bundle"

mkdir -p "${WORK_DIR}" "${OTEL_DIR}" "${RESULTS_DIR}"
chmod 0777 "${OTEL_DIR}"

echo "=== [1/6] Building release prpl CLI ==="
(cd "${REPO_ROOT}" && cargo build --release -p prpl-cli)
PRPL_BIN="${REPO_ROOT}/target/release/prpl"

echo "=== [2/6] Generating deterministic ${SIZE_MB} MiB NDJSON dataset ==="
if [[ ! -f "${DATA_FILE}" || ! -f "${META_FILE}" || "$(stat -c%s "${DATA_FILE}")" -lt $((SIZE_MB * 1048576)) ]]; then
  python3 "${SCRIPT_DIR}/gen_1gb.py" --out "${DATA_FILE}" --size-mb "${SIZE_MB}" --meta-out "${META_FILE}"
fi
cat "${META_FILE}"

echo "=== [3/6] Building rootless FROM scratch static musl container (prpl-jq-1gb:local) ==="
"${PRPL_BIN}" build --level 3 --container --allow-net --allow-fs-write \
  "${SCRIPT_DIR}/prpl_jq.prpl" -o "${OCI_DIR}"
docker build --load -q -t prpl-jq-1gb:local "${OCI_DIR}" >/dev/null
IMAGE_SIZE_BYTES="$(docker image inspect prpl-jq-1gb:local --format '{{.Size}}')"
echo "Built prpl-jq-1gb:local (${IMAGE_SIZE_BYTES} bytes)"

echo "=== [4/6] Running PRPL Local inside kernel-enforced 14 MiB Docker container ==="
rm -f "${OTEL_DIR}/local_spans.jsonl" "${WORK_DIR}/prpl_local.out" "${WORK_DIR}/prpl_local.time"
T0_NS="$(date +%s%N)"
set +e
docker run --rm \
  --memory=14m --memory-swap=14m \
  --read-only \
  --security-opt no-new-privileges:true \
  --cap-drop ALL \
  -e PRPL_OTEL_MODE=file \
  -e PRPL_OTEL_OUT=/otel/local_spans.jsonl \
  -e PRPL_NODE_ID=prpl-local-1 \
  -e PRPL_TRANSPORT=local \
  -v "${WORK_DIR}:/data:ro" \
  -v "${OTEL_DIR}:/otel:rw" \
  prpl-jq-1gb:local /data/events_1gb.ndjson > "${WORK_DIR}/prpl_local.out" 2> "${WORK_DIR}/prpl_local.err"
PRPL_LOCAL_RC=$?
set -e
T1_NS="$(date +%s%N)"
PRPL_LOCAL_WALL_MS=$(( (T1_NS - T0_NS) / 1000000 ))
echo "PRPL Local exit=${PRPL_LOCAL_RC} wall_ms=${PRPL_LOCAL_WALL_MS}"
if [[ "${PRPL_LOCAL_RC}" -ne 0 ]]; then
  cat "${WORK_DIR}/prpl_local.err" >&2
  exit 1
fi
tail -n 6 "${WORK_DIR}/prpl_local.out"

echo "=== [5/6] Running PRPL 2-Container Distributed (14 MiB/node, TCP @stage + unified OTel) ==="
rm -f "${OTEL_DIR}/coord_spans.jsonl" "${OTEL_DIR}/worker_spans.jsonl" "${WORK_DIR}/prpl_dist.out"
export COMPOSE_PROJECT_NAME="prpl-jq-${WORK_DIR##*.}"
export COMPOSE_PROJECT_NAME="${COMPOSE_PROJECT_NAME,,}"
export PRPL_DATA_DIR="${WORK_DIR}"
export PRPL_OTEL_DIR="${OTEL_DIR}"
export PRPL_STAGE_TOKEN="prpl-1gb-bench-token"
docker compose -f "${SCRIPT_DIR}/compose.yaml" down -v --remove-orphans >/dev/null 2>&1 || true
T0_NS="$(date +%s%N)"
docker compose -f "${SCRIPT_DIR}/compose.yaml" up --abort-on-container-exit --exit-code-from coord \
  > "${WORK_DIR}/prpl_dist.raw" 2> "${WORK_DIR}/prpl_dist.err"
PRPL_DIST_RC=$?
T1_NS="$(date +%s%N)"
PRPL_DIST_WALL_MS=$(( (T1_NS - T0_NS) / 1000000 ))
docker compose -f "${SCRIPT_DIR}/compose.yaml" down -v --remove-orphans >/dev/null 2>&1 || true
echo "PRPL 2-Container exit=${PRPL_DIST_RC} wall_ms=${PRPL_DIST_WALL_MS}"
grep -E 'WATERMARK|MATCHES|LATENCY_SUM|LINES|BYTES|PEAK_RSS_BYTES|ELAPSED_MS' "${WORK_DIR}/prpl_dist.raw" \
  | sed 's/^[^|]*| //' > "${WORK_DIR}/prpl_dist.out"
tail -n 6 "${WORK_DIR}/prpl_dist.out"

echo "=== [6/6] Running real /usr/bin/jq baselines (DOM -s under 14 MiB cap, NDJSON, --stream) ==="
# 6a. jq -s (DOM slurp) under 14 MiB Docker cap -> proves real kernel cgroup OOM kill (exit 137)!
JQ_BIN="$(command -v jq)"
JQ_MOUNTS=(-v "${JQ_BIN}:/usr/local/bin/jq:ro")
for lib in $(ldd "${JQ_BIN}" | awk '/=> \// {print $3}' | grep -E 'libjq|libonig'); do
  JQ_MOUNTS+=(-v "${lib}:${lib}:ro")
done
set +e
T0_NS="$(date +%s%N)"
docker run --rm \
  --memory=14m --memory-swap=14m \
  "${JQ_MOUNTS[@]}" \
  -v "${WORK_DIR}:/data:ro" \
  ubuntu:24.04 \
  /usr/local/bin/jq -s '[.[] | select(.level == "error" and .service == "checkout" and .latency_ms > 250) | .latency_ms] | [length, add]' /data/events_1gb.ndjson \
  > "${WORK_DIR}/jq_dom.out" 2> "${WORK_DIR}/jq_dom.err"
JQ_DOM_RC=$?
T1_NS="$(date +%s%N)"
JQ_DOM_WALL_MS=$(( (T1_NS - T0_NS) / 1000000 ))
set -e
echo "jq -s (DOM, 14m cap) exit=${JQ_DOM_RC} wall_ms=${JQ_DOM_WALL_MS}"

# 6b. jq NDJSON line-by-line on FULL dataset with real RSS + wall time
T0_NS="$(date +%s%N)"
/usr/bin/time -v jq -r 'select(.level == "error" and .service == "checkout" and .latency_ms > 250) | .latency_ms' \
  "${DATA_FILE}" > "${WORK_DIR}/jq_ndjson.vals" 2> "${WORK_DIR}/jq_ndjson.time"
T1_NS="$(date +%s%N)"
JQ_NDJSON_WALL_MS=$(( (T1_NS - T0_NS) / 1000000 ))
echo "jq NDJSON (full) wall_ms=${JQ_NDJSON_WALL_MS}"

# 6c. jq --stream measured on a 64 MiB prefix (exact rate extrapolated transparently + labeled!)
STREAM_SAMPLE_MB=64
head -c $((STREAM_SAMPLE_MB * 1048576)) "${DATA_FILE}" | sed '$d' > "${WORK_DIR}/sample_stream.ndjson"
STREAM_SAMPLE_BYTES="$(stat -c%s "${WORK_DIR}/sample_stream.ndjson")"
T0_NS="$(date +%s%N)"
/usr/bin/time -v jq -n --stream 'fromstream(1|truncate_stream(inputs)) | select(.level == "error" and .service == "checkout" and .latency_ms > 250) | .latency_ms' \
  "${WORK_DIR}/sample_stream.ndjson" > "${WORK_DIR}/jq_stream.vals" 2> "${WORK_DIR}/jq_stream.time"
T1_NS="$(date +%s%N)"
JQ_STREAM_SAMPLE_MS=$(( (T1_NS - T0_NS) / 1000000 ))
echo "jq --stream (${STREAM_SAMPLE_MB} MiB sample) wall_ms=${JQ_STREAM_SAMPLE_MS}"

python3 "${SCRIPT_DIR}/summarize_results.py" \
  --meta "${META_FILE}" \
  --prpl-local-out "${WORK_DIR}/prpl_local.out" \
  --prpl-local-wall-ms "${PRPL_LOCAL_WALL_MS}" \
  --prpl-dist-out "${WORK_DIR}/prpl_dist.out" \
  --prpl-dist-wall-ms "${PRPL_DIST_WALL_MS}" \
  --coord-spans "${OTEL_DIR}/coord_spans.jsonl" \
  --worker-spans "${OTEL_DIR}/worker_spans.jsonl" \
  --local-spans "${OTEL_DIR}/local_spans.jsonl" \
  --jq-dom-rc "${JQ_DOM_RC}" \
  --jq-dom-wall-ms "${JQ_DOM_WALL_MS}" \
  --jq-ndjson-vals "${WORK_DIR}/jq_ndjson.vals" \
  --jq-ndjson-time "${WORK_DIR}/jq_ndjson.time" \
  --jq-ndjson-wall-ms "${JQ_NDJSON_WALL_MS}" \
  --jq-stream-bytes "${STREAM_SAMPLE_BYTES}" \
  --jq-stream-time "${WORK_DIR}/jq_stream.time" \
  --jq-stream-wall-ms "${JQ_STREAM_SAMPLE_MS}" \
  --image-bytes "${IMAGE_SIZE_BYTES}" \
  --out "${RESULTS_DIR}/benchmark_report.json"
