"""Summarize inclusive monotonic durations. Nested stages must never be added together."""

from collections import defaultdict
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


def validate_groups(traces, durations, transfer):
    if len(traces) != 1 or set(durations) != set(STAGES):
        raise ValueError("Expected one server run with every stage")
    for group in (STAGES[4:6] + (STAGES[2],), STAGES[6:], STAGES[:2] + (STAGES[3],)):
        if len({len(durations[name]) for name in group}) != 1:
            raise ValueError("Incomplete stage group")
    if set(transfer) != {"http.decode_put", "http.decode_body"}:
        raise ValueError("Missing request decode telemetry")


def summary(path):
    durations = defaultdict(list)
    seen = set()
    traces = set()
    windows = defaultdict(list)
    transfer = defaultdict(list)
    with path.open() as stream:
        for line in stream:
            span = json.loads(line)
            name = span["name"]
            if name not in STAGES and name not in ("http.decode_put", "http.decode_body"):
                continue
            traces.add(span["trace_id"])
            key = span["span_id"]
            if key in seen or span["duration_ns"] < 0:
                raise ValueError("Invalid span duration or duplicate ID")
            seen.add(key)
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
    validate_groups(traces, durations, transfer)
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
    summary(Path(sys.argv[1]))
