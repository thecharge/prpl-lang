"""Measure the extracted candidate and bind scan and search results to its rehearsal."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess

from release_receipts import ROOT, digest

BASE = "release-benchmarks"
SCAN = BASE + "/jq_1gb/results/benchmark_report.json"
GREP = BASE + "/grep_rg/grep_report.json"
IDENTITY = BASE + "/identity.json"
REPORTS = (SCAN, GREP, IDENTITY)
TOOLS = ("prpl", "prpl-jq", "prpl-grep", "prpl-task")
DATA = dict(bytes=1073741839, lines=3890369, expected_matches=77807, expected_latency_sum=34235025)
RUNS = {"jq_ndjson", "jq_dom_14m", "jq_stream", "prpl_local_14m", "prpl_distributed_2c_14m"}


def tools(compiler, expected):
    result = {name: digest(compiler.with_name(name)) for name in TOOLS}
    if result["prpl"] != expected:
        raise ValueError("Wrong benchmark compiler")
    return result


def indexed(rows, required):
    values = {row["id"]: row for row in rows}
    if set(values) != required or len(rows) != len(required):
        raise ValueError("Incomplete or duplicate benchmark results")
    return values


def check_trace(rows, stage):
    calls = {row["span_id"]: row for row in rows if row["name"] == f"stage.{stage}.rpc"}
    workers = [row for row in rows if row["name"] == f"stage.{stage}.exec"]
    if len(calls) < 10 or len(calls) != len(workers):
        raise ValueError("Missing benchmark trace pairs")
    if len({row["trace_id"] for row in rows}) != 1:
        raise ValueError("Separate benchmark traces")
    for child in workers:
        parent = calls.pop(child["parent_span_id"], None)
        if not parent or min(parent["duration_ns"], child["duration_ns"]) <= 0:
            raise ValueError("Broken benchmark trace link")
        for field in ("bytes_in", "matches"):
            if parent["attributes"][field] != child["attributes"][field]:
                raise ValueError("Different benchmark payload")


def check_scan(scan):
    data = scan["dataset"]
    if any(data[key] != value for key, value in DATA.items()) or data["parity_verified"] is not True:
        raise ValueError("Wrong benchmark dataset")
    if not re.fullmatch("[0-9a-f]{64}", data["sha256"]):
        raise ValueError("Missing benchmark dataset digest")
    rows = indexed(scan["runs"], RUNS)
    if rows["jq_dom_14m"]["exit_code"] != 137 or rows["jq_dom_14m"]["oom_killed"] is not True:
        raise ValueError("Missing DOM limit result")
    expected = dict(memory_max=14680064, swap_max=0, oom_kill_before=0, oom_kill_after=1, exit=137)
    if rows["jq_dom_14m"].get("cgroup") != expected:
        raise ValueError("Missing cgroup OOM evidence")
    for key in ("jq_ndjson", "prpl_local_14m", "prpl_distributed_2c_14m"):
        row = rows[key]
        if row["matches"] != DATA["expected_matches"] or row["latency_sum"] != DATA["expected_latency_sum"]:
            raise ValueError(f"Incorrect streaming output from {key}")
    local = rows["prpl_local_14m"]
    dist = rows["prpl_distributed_2c_14m"]
    peaks = (local["peak_rss_bytes"], dist["coord_peak_rss_bytes"], dist["worker_peak_rss_bytes"])
    if min(peaks) <= 0 or max(peaks) > 14 * 1024**2:
        raise ValueError("Streaming memory outside the limit")
    check_trace(scan["otel_trace"]["sampled_waterfall"], "scan")


def check_grep(grep, tool_hash):
    if grep["prpl_grep_sha256"] != tool_hash or not re.fullmatch("[0-9a-f]{64}", grep["corpus_sha256"]):
        raise ValueError("Wrong grep binary or missing corpus")
    rows = indexed(grep["workloads"], {"W1", "W2", "W3", "W4", "W5"})
    if grep["corpus_mb"] != 128 or any(row["parity_ok"] is not True for row in rows.values()):
        raise ValueError("Incorrect search output or corpus")
    if grep["distributed"]["parity_ok"] is not True:
        raise ValueError("Incorrect distributed search output")
    check_trace(grep["distributed"]["otel_spans"], "grep")


def outputs(folder):
    return {name: digest(folder / name) for name in (SCAN, GREP)}


def verify(folder, revision, compiler, owner):
    record = json.loads((folder / IDENTITY).read_bytes())
    if record["commit"] != revision or record["owner"] != owner or record["tools"]["prpl"] != compiler:
        raise ValueError("Benchmark identity mismatch")
    if record["outputs"] != outputs(folder) or set(record["tools"]) != set(TOOLS):
        raise ValueError("Changed benchmark results or tool inventory")
    check_scan(json.loads((folder / SCAN).read_bytes()))
    check_grep(json.loads((folder / GREP).read_bytes()), record["tools"]["prpl-grep"])


def measure(folder, compiler, expected, revision, owner):
    initial = tools(compiler, expected)
    destination = folder / BASE
    destination.mkdir()
    env = dict(os.environ, PRPL_BIN=str(compiler), PRPL_BENCHMARK_ROOT=str(destination),
               PRPL_BENCH_SIZE_MB="1024", PRPL_RELEASE_ID=owner)
    for suite in ("jq_1gb", "grep_rg"):
        subprocess.run(["bash", ROOT / "benchmarks" / suite / "run_benchmark.sh"], env=env, cwd=ROOT, check=True)
        if initial != tools(compiler, expected):
            raise ValueError("Benchmark tool changed during measurement")
    identity = dict(commit=revision, owner=owner, tools=initial, outputs=outputs(folder))
    (folder / IDENTITY).write_text(json.dumps(identity, sort_keys=True))
    verify(folder, revision, expected, owner)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("expected")
    parser.add_argument("revision")
    parser.add_argument("owner")
    args = parser.parse_args()
    measure(args.folder.absolute(), args.compiler.absolute(), args.expected, args.revision, args.owner)
