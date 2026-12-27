#!/usr/bin/env python3
"""Verify benchmark bit-exact parity + unified OTel trace_id and emit real benchmark_report.json."""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import platform
import re
import subprocess
from pathlib import Path


def parse_prpl_out(path: Path) -> dict[str, object]:
    watermarks: list[dict[str, int]] = []
    metrics: dict[str, int] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.strip().split()
        if not parts:
            continue
        if parts[0] == "WATERMARK" and len(parts) >= 4:
            watermarks.append(
                {
                    "mb_processed": int(parts[1]),
                    "rss_bytes": int(parts[2]),
                    "matches_so_far": int(parts[3]),
                }
            )
        elif len(parts) == 2 and parts[0] in {
            "MATCHES",
            "LATENCY_SUM",
            "LINES",
            "BYTES",
            "PEAK_RSS_BYTES",
            "ELAPSED_MS",
        }:
            metrics[parts[0].lower()] = int(parts[1])
    return {"metrics": metrics, "watermarks": watermarks}


def parse_time_v_rss_bytes(path: Path) -> int:
    text = path.read_text(encoding="utf-8", errors="replace")
    m = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", text)
    return int(m.group(1)) * 1024 if m else 0


def parse_spans(path: Path) -> list[dict[str, object]]:
    if not path.is_file():
        return []
    out: list[dict[str, object]] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        out.append(json.loads(line))
    return out


def linked_worker_peak(rpc_spans, exec_spans):
    trace_id = str(rpc_spans[0]["trace_id"])
    coord_id_set = {str(s["span_id"]) for s in rpc_spans}
    matched_links = 0
    worker_peak_rss = 0
    for ws in exec_spans:
        if str(ws["trace_id"]) != trace_id:
            raise SystemExit(
                f"ERROR: trace_id mismatch between coord ({trace_id}) and worker ({ws['trace_id']})"
            )
        if str(ws["parent_span_id"]) in coord_id_set:
            matched_links += 1
        rss = int(ws.get("attributes", {}).get("rss_peak_bytes", 0))
        worker_peak_rss = max(rss, worker_peak_rss)
    linked = {str(span["parent_span_id"]) for span in exec_spans}
    if linked != coord_id_set or matched_links != len(exec_spans) or len(exec_spans) != len(rpc_spans):
        raise SystemExit("ERROR: incomplete parent and worker trace links")

    return trace_id, worker_peak_rss


def sample_waterfall(
    coord_spans: list[dict[str, object]], worker_spans: list[dict[str, object]]
) -> tuple[str, int, list[dict[str, object]]]:
    rpc_spans = [s for s in coord_spans if s.get("name") == "stage.scan.rpc"]
    exec_spans = [s for s in worker_spans if s.get("name") == "stage.scan.exec"]
    if not rpc_spans or not exec_spans:
        raise SystemExit(
            f"ERROR: missing distributed OTel spans (rpc={len(rpc_spans)}, exec={len(exec_spans)})"
        )
    trace_id, worker_peak_rss = linked_worker_peak(rpc_spans, exec_spans)

    # Build a compact representative waterfall (root + pipeline + 24 evenly spaced RPC/Worker pairs)
    selected: list[dict[str, object]] = []
    for s in coord_spans:
        if s.get("name") in {"program", "jq_pipeline"}:
            selected.append(s)
    exec_by_parent = {str(ws["parent_span_id"]): ws for ws in exec_spans}
    n = len(rpc_spans)
    step = max(1, n // 24)
    for idx in range(0, n, step):
        rs = rpc_spans[idx]
        chunk = {"chunk_index": idx, "chunk_offset_mb": round(idx * 262144 / (1024 * 1024), 2)}
        selected.append({**rs, **chunk})
        child = exec_by_parent.get(str(rs["span_id"]))
        if child:
            selected.append({**child, **chunk})
        if len(selected) >= 52:
            break
    return trace_id, worker_peak_rss, selected


def cgroup_evidence(path):
    rows = [line.split()[1:] for line in path.read_text().splitlines() if line.startswith("CGROUP ")]
    if rows != [["14680064", "0", "0", "1", "137"]]:
        raise ValueError("Missing or incorrect cgroup OOM evidence")
    keys = ("memory_max", "swap_max", "oom_kill_before", "oom_kill_after", "exit")
    return dict(zip(keys, map(int, rows[0]), strict=True))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--meta", required=True)
    ap.add_argument("--data", type=Path, required=True)
    ap.add_argument("--prpl-local-out", required=True)
    ap.add_argument("--prpl-local-wall-ms", type=int, required=True)
    ap.add_argument("--prpl-dist-out", required=True)
    ap.add_argument("--prpl-dist-wall-ms", type=int, required=True)
    ap.add_argument("--coord-spans", required=True)
    ap.add_argument("--worker-spans", required=True)
    ap.add_argument("--local-spans", required=True)
    ap.add_argument("--jq-dom-rc", type=int, required=True)
    ap.add_argument("--jq-dom-events", type=Path, required=True)
    ap.add_argument("--jq-dom-wall-ms", type=int, required=True)
    ap.add_argument("--jq-ndjson-vals", required=True)
    ap.add_argument("--jq-ndjson-time", required=True)
    ap.add_argument("--jq-ndjson-wall-ms", type=int, required=True)
    ap.add_argument("--jq-stream-bytes", type=int, required=True)
    ap.add_argument("--jq-stream-time", required=True)
    ap.add_argument("--jq-stream-wall-ms", type=int, required=True)
    ap.add_argument("--image-bytes", type=int, required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()

    meta = json.loads(Path(args.meta).read_text(encoding="utf-8"))
    with args.data.open("rb") as stream:
        dataset_digest = hashlib.file_digest(stream, "sha256").hexdigest()
    dataset_bytes = int(meta["bytes"])
    dataset_mb = dataset_bytes / (1024.0 * 1024.0)
    expected_matches = int(meta["expected_matches"])
    expected_lat_sum = int(meta["expected_latency_sum"])

    local = parse_prpl_out(Path(args.prpl_local_out))
    dist = parse_prpl_out(Path(args.prpl_dist_out))
    local_m = local["metrics"]
    dist_m = dist["metrics"]
    for mode, counts in (("local", local_m), ("distributed", dist_m)):
        if counts["bytes"] != dataset_bytes or counts["lines"] != int(meta["lines"]):
            raise ValueError(f"{mode} scanner did not process the full dataset")

    # Verify jq NDJSON values
    jq_vals = [
        int(x)
        for x in Path(args.jq_ndjson_vals).read_text(encoding="utf-8").splitlines()
        if x.strip()
    ]
    jq_matches = len(jq_vals)
    jq_lat_sum = sum(jq_vals)
    jq_ndjson_rss = parse_time_v_rss_bytes(Path(args.jq_ndjson_time))
    jq_stream_rss = parse_time_v_rss_bytes(Path(args.jq_stream_time))

    # Strict bit-identical parity assertions!
    assert local_m["matches"] == expected_matches, f"local matches {local_m['matches']} != {expected_matches}"
    assert local_m["latency_sum"] == expected_lat_sum, f"local lat {local_m['latency_sum']} != {expected_lat_sum}"
    assert dist_m["matches"] == expected_matches, f"dist matches {dist_m['matches']} != {expected_matches}"
    assert dist_m["latency_sum"] == expected_lat_sum, f"dist lat {dist_m['latency_sum']} != {expected_lat_sum}"
    assert jq_matches == expected_matches, f"jq matches {jq_matches} != {expected_matches}"
    assert jq_lat_sum == expected_lat_sum, f"jq lat {jq_lat_sum} != {expected_lat_sum}"

    # Verify strict 14 MiB cap on PRPL local & distributed
    cap_bytes = 14 * 1024 * 1024
    local_peak = int(local_m["peak_rss_bytes"])
    coord_peak = int(dist_m["peak_rss_bytes"])
    assert local_peak <= cap_bytes, f"PRPL Local exceeded 14 MiB: {local_peak}"
    assert coord_peak <= cap_bytes, f"PRPL Coord exceeded 14 MiB: {coord_peak}"

    # Verify unified OTel trace across containers
    coord_spans = parse_spans(Path(args.coord_spans))
    worker_spans = parse_spans(Path(args.worker_spans))
    local_spans = parse_spans(Path(args.local_spans))
    trace_id, worker_peak, waterfall = sample_waterfall(coord_spans, worker_spans)
    assert worker_peak <= cap_bytes, f"PRPL Worker exceeded 14 MiB: {worker_peak}"

    jq_ver = (
        subprocess.run(["jq", "--version"], capture_output=True, text=True, check=False).stdout.strip()
        or "jq"
    )

    local_exec_ms = max(1, int(local_m.get("elapsed_ms", args.prpl_local_wall_ms)))
    dist_exec_ms = max(1, int(dist_m.get("elapsed_ms", args.prpl_dist_wall_ms)))
    jq_ndjson_ms = max(1, args.jq_ndjson_wall_ms)
    jq_stream_rate_mbs = round(
        (args.jq_stream_bytes / (1024.0 * 1024.0)) / max(0.001, args.jq_stream_wall_ms / 1000.0), 2
    )
    jq_stream_est_full_ms = int((dataset_mb / max(0.01, jq_stream_rate_mbs)) * 1000.0)

    report = {
        "schema_version": "1.0.0",
        "generated_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "host": {
            "platform": platform.platform(),
            "machine": platform.machine(),
            "jq_version": jq_ver,
            "prpl_container_image_bytes": args.image_bytes,
            "memory_cap_bytes": cap_bytes,
            "memory_cap_mb": 14.0,
        },
        "dataset": {
            "sha256": dataset_digest,
            "bytes": dataset_bytes,
            "size_mb": round(dataset_mb, 2),
            "lines": int(meta["lines"]),
            "expected_matches": expected_matches,
            "expected_latency_sum": expected_lat_sum,
            "parity_verified": True,
        },
        "runs": [
            {
                "id": "jq_dom_14m",
                "label": "jq -s (DOM Slurp, 14 MB cap)",
                "engine": "jq",
                "mode": "dom_slurp_14m_cap",
                "status": "oom_killed" if args.jq_dom_rc == 137 else f"exit_{args.jq_dom_rc}",
                "exit_code": args.jq_dom_rc,
                "oom_killed": args.jq_dom_rc == 137,
                "cgroup": cgroup_evidence(args.jq_dom_events),
                "wall_ms": args.jq_dom_wall_ms,
                "peak_rss_mb": 14.0 if args.jq_dom_rc == 137 else None,
                "throughput_mb_s": 0.0,
                "note": "Kernel cgroup OOM-killed (SIGKILL / exit 137) under --memory=14m --memory-swap=14m",
            },
            {
                "id": "jq_ndjson",
                "label": "jq (NDJSON Line-by-Line)",
                "engine": "jq",
                "mode": "ndjson_host",
                "status": "ok",
                "exit_code": 0,
                "oom_killed": False,
                "wall_ms": jq_ndjson_ms,
                "peak_rss_bytes": jq_ndjson_rss,
                "peak_rss_mb": round(jq_ndjson_rss / (1024.0 * 1024.0), 2),
                "throughput_mb_s": round(dataset_mb / (jq_ndjson_ms / 1000.0), 2),
                "matches": jq_matches,
                "latency_sum": jq_lat_sum,
            },
            {
                "id": "jq_stream",
                "label": "jq --stream (64 MiB measured)",
                "engine": "jq",
                "mode": "stream_sampled_64mb",
                "status": "ok",
                "exit_code": 0,
                "oom_killed": False,
                "sample_bytes": args.jq_stream_bytes,
                "sample_wall_ms": args.jq_stream_wall_ms,
                "wall_ms": jq_stream_est_full_ms,
                "peak_rss_bytes": jq_stream_rss,
                "peak_rss_mb": round(jq_stream_rss / (1024.0 * 1024.0), 2),
                "throughput_mb_s": jq_stream_rate_mbs,
                "note": "Measured on 64 MiB prefix; full 1 GiB wall_ms scaled from measured MB/s rate",
            },
            {
                "id": "prpl_local_14m",
                "label": "PRPL Local (14 MB Docker cap)",
                "engine": "prpl",
                "mode": "local_14m_scratch",
                "status": "ok",
                "exit_code": 0,
                "oom_killed": False,
                "container_wall_ms": args.prpl_local_wall_ms,
                "wall_ms": local_exec_ms,
                "peak_rss_bytes": local_peak,
                "peak_rss_mb": round(local_peak / (1024.0 * 1024.0), 2),
                "throughput_mb_s": round(dataset_mb / (local_exec_ms / 1000.0), 2),
                "matches": local_m["matches"],
                "latency_sum": local_m["latency_sum"],
                "otel_span_count": len(local_spans),
                "watermarks": local["watermarks"],
            },
            {
                "id": "prpl_distributed_2c_14m",
                "label": "PRPL 2-Container @stage TCP (14 MB/node)",
                "engine": "prpl",
                "mode": "distributed_2_containers_14m_scratch",
                "status": "ok",
                "exit_code": 0,
                "oom_killed": False,
                "container_wall_ms": args.prpl_dist_wall_ms,
                "wall_ms": dist_exec_ms,
                "coord_peak_rss_bytes": coord_peak,
                "coord_peak_rss_mb": round(coord_peak / (1024.0 * 1024.0), 2),
                "worker_peak_rss_bytes": worker_peak,
                "worker_peak_rss_mb": round(worker_peak / (1024.0 * 1024.0), 2),
                "peak_rss_bytes": max(coord_peak, worker_peak),
                "peak_rss_mb": round(max(coord_peak, worker_peak) / (1024.0 * 1024.0), 2),
                "throughput_mb_s": round(dataset_mb / (dist_exec_ms / 1000.0), 2),
                "matches": dist_m["matches"],
                "latency_sum": dist_m["latency_sum"],
                "otel_coord_span_count": len(coord_spans),
                "otel_worker_span_count": len(worker_spans),
                "watermarks": dist["watermarks"],
            },
        ],
        "otel_trace": {
            "unified_trace_id": trace_id,
            "coord_node": "prpl-coord-1",
            "worker_node": "prpl-worker-2",
            "transport": "tcp",
            "chunk_bytes": 262144,
            "total_coord_spans": len(coord_spans),
            "total_worker_spans": len(worker_spans),
            "sampled_waterfall": waterfall,
        },
    }
    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"SUCCESS: wrote real benchmark report to {out_path}")
    for r in report["runs"]:
        print(
            f"  - {r['label']}: status={r['status']} wall_ms={r['wall_ms']} "
            f"peak_rss_mb={r['peak_rss_mb']} throughput={r['throughput_mb_s']} MB/s"
        )
    print(
        f"  - Unified OTel trace_id={trace_id} "
        f"(coord_spans={len(coord_spans)}, worker_spans={len(worker_spans)})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
