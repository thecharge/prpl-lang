"""Compare complete rehearsals using stable IDs and each run's recorded policy."""

import argparse
import json
from pathlib import Path

from release_graph import isolated, snapshot, validate, verify_checks, verify_order
from release_scope import DELIVERY_SECONDS


def check_intervals(rows, allowed, edges):
    remaining = []
    previous_end = 0
    for row in rows:
        batch = row.get("batch")
        if not remaining:
            if row["started_ns"] < previous_end:
                raise ValueError("Unexpected overlap between release stages")
            group = batch or [row["stage"]]
            started = row["started_ns"]
            if batch and (not set(batch) <= allowed or not 2 <= len(batch) <= 3):
                raise ValueError("Unapproved parallel release stages")
            remaining = list(group)
        if remaining.pop(0) != row["stage"] or row["started_ns"] != started:
            raise ValueError("Missing or shifted parallel stage")
        if group != (batch or [row["stage"]]) or edges[row["stage"]].intersection(group):
            raise ValueError("Parallel stage conflicts with a prerequisite")
        previous_end = max(previous_end, started + row["elapsed_ns"])
    if remaining:
        raise ValueError("Unfinished release group")


def complete(receipt, edges):
    rows = receipt["stages"]
    verify_order(edges, [row["stage"] for row in rows])
    for row in rows:
        if type(row.get("exit")) is not int or row["exit"] != 0:
            raise ValueError(f"Missing or failed stage {row['stage']}")
        for key in ("elapsed_ns", "started_ns", "start_bytes", "end_bytes"):
            if type(row.get(key)) is not int or row[key] < 0:
                raise ValueError(f"Invalid {key} in {row['stage']}")
        if not row["elapsed_ns"]:
            raise ValueError("Invalid stage duration")
    check_intervals(rows, isolated(receipt["graph"]), edges)
    return rows


def verify_cleanup(cleanup, stages, distribution):
    duration = cleanup.get("elapsed_seconds")
    if type(cleanup.get("exit")) is not int or cleanup["exit"] or cleanup["errors"] != []:
        raise ValueError("Release cleanup failed")
    if type(duration) not in (int, float) or not 0 < duration <= DELIVERY_SECONDS:
        raise ValueError("Missing or excessive delivery duration")
    if cleanup.get("limit_seconds") != DELIVERY_SECONDS or not cleanup.get("owner"):
        raise ValueError("Missing release identity or incorrect deadline")
    if sum(row["elapsed_ns"] for row in stages) > duration * 1_000_000_000:
        raise ValueError("Stages exceed the recorded duration")
    parent = next(row for row in stages if row["stage"] == "run.distribution")
    if distribution[0]["started_ns"] < parent["started_ns"]:
        raise ValueError("Distribution started before its parent")
    if distribution[-1]["started_ns"] + distribution[-1]["elapsed_ns"] > parent["started_ns"] + parent["elapsed_ns"]:
        raise ValueError("Distribution finished after its parent")


def read_run(directory, current=False):
    stages = json.loads((directory / "stages.json").read_text())
    distribution = json.loads((directory / "distribution.json").read_text())
    cleanup = json.loads((directory / "cleanup.json").read_text())
    recorded = stages.get("graph")
    if not recorded or recorded != distribution.get("graph") or (current and recorded != snapshot()):
        raise ValueError("Missing, stale or inconsistent release graph")
    graph = validate(recorded)
    if stages["commit"] != distribution["commit"] or not stages["commit"]:
        raise ValueError(f"Conflicting release revisions in {directory}")
    if any(receipt.get("owner") != cleanup["owner"] for receipt in (stages, distribution)):
        raise ValueError("Different release invocations")
    outer = complete(stages, graph["run"])
    inner = complete(distribution, graph["dist"])
    verify_cleanup(cleanup, outer, inner)
    checks = verify_checks(directory, graph, cleanup["owner"])
    return stages["commit"], outer + inner + checks, cleanup


def difference(name, left, right):
    if not left or not right:
        return dict(stage=name, change="added" if right else "removed", baseline=left, candidate=right)
    row = {"stage": name}
    for key in ("elapsed_ns", "start_bytes", "end_bytes"):
        if key in left and key in right:
            row[key] = {"baseline": left[key], "candidate": right[key], "delta": right[key] - left[key]}
    if "reused" in left:
        row["reused"] = {"baseline": left["reused"], "candidate": right["reused"]}
    return row


def compare(before, after):
    if before.samefile(after):
        raise ValueError("Select two different rehearsal directories")
    baseline, old, first = read_run(before)
    candidate, new, second = read_run(after)
    if first["owner"] == second["owner"]:
        raise ValueError("Both reports describe the same invocation")
    left = {row["stage"]: row for row in old}
    right = {row["stage"]: row for row in new}
    rows = [difference(name, left.get(name), right.get(name)) for name in left | right]
    return {"baseline": baseline, "candidate": candidate, "comparison": rows,
            "elapsed_seconds": [first["elapsed_seconds"], second["elapsed_seconds"]]}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    print(json.dumps(compare(args.baseline, args.candidate), indent=2))
