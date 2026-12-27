"""Compare two complete release rehearsals recorded on this machine."""

import argparse
import json
from pathlib import Path

from release_scope import DELIVERY_SECONDS


def complete(directory, filename, count):
    receipt = json.loads((directory / filename).read_text())
    rows = receipt["stages"]
    if len(rows) != count:
        raise ValueError(f"{directory} has an incomplete {filename}")
    for index, row in enumerate(rows, 1):
        number = row["stage"].split()[0].strip("[]")
        if number != f"{index}/{count}" or row.get("exit") != 0:
            raise ValueError(f"Missing or failed stage {index} in {directory}")
        if row["elapsed_ns"] <= 0 or min(row["start_bytes"], row["end_bytes"]) < 0:
            raise ValueError("Invalid duration or disk usage")
    return receipt


def read_run(directory):
    stages = complete(directory, "stages.json", 7)
    distribution = complete(directory, "distribution.json", 11)
    cleanup = json.loads((directory / "cleanup.json").read_text())
    if stages["commit"] != distribution["commit"] or cleanup["exit"] or cleanup["errors"]:
        raise ValueError(f"Unqualified release evidence in {directory}")
    duration = cleanup.get("elapsed_seconds")
    if type(duration) not in (int, float) or not 0 < duration <= DELIVERY_SECONDS:
        raise ValueError(f"Missing or excessive delivery duration in {directory}")
    if cleanup.get("limit_seconds") != DELIVERY_SECONDS or not cleanup.get("owner"):
        raise ValueError(f"Missing release identity or incorrect deadline in {directory}")
    if sum(row["elapsed_ns"] for row in stages["stages"]) > duration * 1_000_000_000:
        raise ValueError(f"Stages exceed the recorded duration in {directory}")
    return stages["commit"], stages["stages"] + distribution["stages"], cleanup


def compare(before, after):
    if before.samefile(after):
        raise ValueError("Select two different rehearsal directories")
    baseline, old, first = read_run(before)
    candidate, new, second = read_run(after)
    if first["owner"] == second["owner"]:
        raise ValueError("Both reports describe the same invocation")
    # Compare like with like when the compiler package moved ahead of deep assurance.
    if "Deep Assurance" in old[7]["stage"] and "Deep Assurance" in new[8]["stage"]:
        old[7], old[8] = old[8], old[7]
    if "Deep Assurance" in new[7]["stage"] and "Deep Assurance" in old[8]["stage"]:
        new[7], new[8] = new[8], new[7]
    rows = []
    for left, right in zip(old, new, strict=True):
        row = {"stage": right["stage"]}
        for key in ("elapsed_ns", "start_bytes", "end_bytes"):
            row[key] = {"baseline": left[key], "candidate": right[key], "delta": right[key] - left[key]}
        rows.append(row)
    return {"baseline": baseline, "candidate": candidate, "comparison": rows,
            "elapsed_seconds": [first["elapsed_seconds"], second["elapsed_seconds"]]}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    print(json.dumps(compare(args.baseline, args.candidate), indent=2))
