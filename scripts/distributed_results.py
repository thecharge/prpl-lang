"""Check historical stage samples before the benchmark explorer can use them."""
from collections import Counter
import hashlib
import json

from site_sources import ROOT

SCAN = "1b19f8682c624265dd9cd169a4f95221e2dca2ce8c0aac5a7c779a7050afb9b8"
GREP = "bf5e2e403f646f9d2e2023339a43ad1f13ceccd65b66bfcf593c91a147662fd6"


def pair(stage, nodes, trace, call, worker):
    if (call["name"], worker["name"]) != (f"stage.{stage}.rpc", f"stage.{stage}.exec"):
        raise ValueError("unexpected call or execution")
    if (call["node_id"], worker["node_id"]) != nodes or worker["parent_span_id"] != call["span_id"]:
        raise ValueError("wrong stage nodes or parent")
    for row in (call, worker):
        if row["trace_id"] != trace or row["transport"] != "tcp" or row["duration_ns"] <= 0:
            raise ValueError("inconsistent stage span")
        if row["attributes"]["bytes_in"] <= 0 or row["attributes"]["rss_peak_bytes"] <= 0:
            raise ValueError("missing stage measurements")
    if not (0 < call["start_time_unix_nano"] <= worker["start_time_unix_nano"]
            < worker["end_time_unix_nano"] <= call["end_time_unix_nano"]):
        raise ValueError("unmatched stage timestamps")
    for field in ("bytes_in", "matches"):
        if call["attributes"][field] != worker["attributes"][field]:
            raise ValueError("unmatched stage payload")
    if stage == "scan" and call["chunk_index"] != worker["chunk_index"]:
        raise ValueError("unmatched chunk")


def validate(stage, report):
    if stage == "scan":
        data = report["otel_trace"]
        rows = data["sampled_waterfall"]
        nodes = (data["coord_node"], data["worker_node"])
        trace = data["unified_trace_id"]
        # The program and the worker of chunk zero share a span ID. Plot only independent pairs.
        if len(rows) != 52 or rows[1]["span_id"] != rows[3]["span_id"] or rows[2]["chunk_index"] != 0:
            raise ValueError("review the historical scan exclusions")
        spans = rows[4:]
    else:
        data = report["distributed"]
        rows = spans = data["otel_spans"]
        if len(rows) != 20 or data["stage"] != "grep":
            raise ValueError("missing grep samples")
        nodes = ("coord-grep", "worker-grep")
        trace = spans[0]["trace_id"]
    counts = Counter(row["span_id"] for row in rows)
    if any(counts[row["span_id"]] != 1 for row in spans):
        raise ValueError("ambiguous span identity")
    for call, worker in zip(spans[::2], spans[1::2], strict=True):
        pair(stage, nodes, trace, call, worker)


def publish(out):
    for stage, source, stamp in (("scan", "jq_1gb/results/benchmark_report.json", SCAN),
                                 ("grep", "grep_rg/grep_report.json", GREP)):
        path = ROOT/"benchmarks"/source
        payload = path.read_bytes()
        if hashlib.sha256(payload).hexdigest() != stamp:
            raise ValueError(f"Unreviewed distributed {stage} evidence")
        validate(stage, json.loads(payload))
        (out/path.name).write_bytes(payload)
