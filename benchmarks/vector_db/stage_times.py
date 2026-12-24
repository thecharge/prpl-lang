"""Summarize inclusive monotonic durations. Nested stages must never be added together."""

from collections import Counter, defaultdict
import json
from pathlib import Path
import sys

STAGES = (
    "ingest.http", "ingest.parse", "ingest.quantize", "ingest.slab_write",
    "index.plan_neighbors", "index.publish_edges",
    "search.parse_query", "search.walk_layer", "search.rerank",
)


def occupied(intervals):
    """Count each nanosecond once, even when several workers run together."""
    total = end = 0
    for start, stop in sorted(intervals):
        if start < 0 or stop <= start:
            raise ValueError("Invalid stage interval")
        total += max(0, stop - max(start, end))
        end = max(stop, end)
    return total


def concurrent_spans(intervals):
    changes = defaultdict(int)
    for start, stop in intervals:
        if start < 0 or stop <= start:
            raise ValueError("Invalid span endpoints")
        changes[start] += 1
        changes[stop] -= 1
    elapsed = defaultdict(int)
    previous = running = 0
    for moment, delta in sorted(changes.items()):
        if running:
            elapsed[running] += moment - previous
        running += delta
        previous = moment
    return sorted(elapsed.items())


def index_window(planning, publication):
    active = occupied(planning + publication)
    overlap = occupied(planning) + occupied(publication) - active
    print("index_active_ns", active, "plan_publish_overlap_ns", overlap)
    for count, elapsed in concurrent_spans(planning + publication):
        print("concurrent_index_spans", count, "elapsed_ns", elapsed)
    return active, overlap


def validate_run(spans, node):
    """Keep the server's indexing trace separate from per-request HTTP traces."""
    roots = [s for s in spans if s["name"] == "program"]
    if len(roots) != 1 or not node:
        raise ValueError("Expected one program interval")
    root = roots[0]
    requests = defaultdict(list)
    background = {"program", "ingest.quantize", "index.plan_neighbors", "index.publish_edges"}
    for span in spans:
        if span["node_id"] != node or not (
                root["start_time_unix_nano"] <= span["start_time_unix_nano"]
                <= span["end_time_unix_nano"] <= root["end_time_unix_nano"]):
            raise ValueError("Span outside this server run")
        if (span["name"] in background) != (span["trace_id"] == root["trace_id"]):
            raise ValueError("Unexpected indexing or HTTP trace")
        if span["name"] not in background:
            requests[span["trace_id"]].append(span)
    for request in requests.values():
        validate_request(request)


def validate_request(spans):
    names = Counter(s["name"] for s in spans)
    if names == Counter(["http.decode_put"]) or names == Counter(["http.decode_body", *STAGES[6:]]):
        return
    if names != Counter(["http.decode_put", "ingest.http", "ingest.parse", "ingest.slab_write"]):
        raise ValueError("Incomplete or merged request trace")
    upload = next(s for s in spans if s["name"] == "ingest.http")
    for child in spans:
        if child["name"] in ("ingest.parse", "ingest.slab_write") and (
                child["parent_span_id"] != upload["span_id"]
                or child["start_time_unix_nano"] < upload["start_time_unix_nano"]
                or child["end_time_unix_nano"] > upload["end_time_unix_nano"]):
            raise ValueError("Unrelated upload stages")


def validate_groups(durations, transfer):
    if set(durations) != set(STAGES):
        raise ValueError("Expected one server run with every stage")
    for group in (STAGES[4:6] + (STAGES[2],), STAGES[6:], STAGES[:2] + (STAGES[3],)):
        if len({len(durations[name]) for name in group}) != 1:
            raise ValueError("Incomplete stage group")
    if set(transfer) != {"http.decode_put", "http.decode_body"}:
        raise ValueError("Missing request decode telemetry")


def summary(path, node=None):
    durations = defaultdict(list)
    seen = set()
    spans = []
    windows = defaultdict(list)
    transfer = defaultdict(list)
    with path.open() as stream:
        for line in stream:
            span = json.loads(line)
            name = span["name"]
            if name not in STAGES and name not in ("program", "http.decode_put", "http.decode_body"):
                continue
            spans.append(span)
            key = span["span_id"]
            if key in seen or span["duration_ns"] < 0:
                raise ValueError("Invalid span duration or duplicate ID")
            seen.add(key)
            if name == "program":
                continue
            if name in ("http.decode_put", "http.decode_body"):
                attrs = span["attributes"]
                elapsed = span["duration_ns"]
                received = attrs["socket_read_ns"]
                if not 0 <= received <= elapsed:
                    raise ValueError("Invalid receive time")
                transfer[name].append((attrs["bytes_in"], received, elapsed - received))
                continue
            if name in (*STAGES[4:6], "ingest.http"):
                start = span["start_time_unix_nano"]
                windows[name].append((start, start + span["duration_ns"]))
            durations[name].append(span["duration_ns"])
    validate_run(spans, node if node is not None else (spans[0]["node_id"] if spans else None))
    validate_groups(durations, transfer)
    print("stage calls body_bytes socket_read_ns remaining_decode_ns")
    for name, calls in sorted(transfer.items()):
        print(name, len(calls), *map(sum, zip(*calls)))
    print("stage calls inclusive_ns mean_us")
    for name in STAGES:
        times = durations[name]
        print(name, len(times), sum(times), f"{sum(times)/len(times)/1000:.3f}")

    result = index_window(windows[STAGES[4]], windows[STAGES[5]])
    index = windows[STAGES[4]] + windows[STAGES[5]]
    upload = windows["ingest.http"]
    print("index_handler_overlap_ns", result[0] + occupied(upload) - occupied(index + upload))
    return result


if __name__ == "__main__":
    summary(Path(sys.argv[1]), *sys.argv[2:])
