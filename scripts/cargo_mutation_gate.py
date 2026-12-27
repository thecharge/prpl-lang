"""Supervised Cargo mutation builds, pristine tests and independently replayed replacements."""

from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import mutation_build as build
import mutation_bundle_controls as controls
import mutation_bundle_replay as replay
import mutation_cargo_graph as graph
import mutation_history
import mutation_plan as plan
from release_receipts import ROOT, digest, encode, fingerprint


MODE = "cargo-replacements-v1"
REPORT = "cargo-bundles.json"


def compare_inventories(rows, baseline, changed):
    packages = {row["package"] for row in rows}

    def names(group):
        entries = {item["target"]: item["tests"] for item in group}
        if len(entries) != len(group) or {k.split("/")[0] for k, v in entries.items() if v} != packages:
            raise ValueError("Missing or repeated Cargo test target")
        return entries

    if names(baseline) != names(changed):
        raise ValueError("Cargo test inventory changed during bundling")


def validate(rows, data):
    if data["mode"] != MODE or data["inventory"] != fingerprint(rows):
        raise ValueError("Changed Cargo bundle inventory")
    baseline, changed = data["baseline"], data["instrumented"]
    compare_inventories(rows, baseline, changed)
    if controls.verify(data["controls"], baseline) <= 0:
        raise ValueError("Missing baseline tests")
    build.validate_rejections(rows, data["rejections"], data["errors"])
    result = data["replay"]
    if result["targets"] != changed or sorted(result["rejected"]) != sorted(map(int, data["errors"])):
        raise ValueError("Cargo bundle artifacts or compiler rejections changed")
    if replay.verified(rows, result) != len(rows):
        raise ValueError("Missing individual Cargo mutation evidence")
    return Counter(row["name"] for row in rows)


def verified(folder, expected=None):
    raw = folder / REPORT
    stamp = digest(raw)
    report = json.loads(raw.read_bytes())
    rows = report["rows"]
    if expected is not None and fingerprint(rows) != fingerprint(expected):
        raise ValueError("Different replacement spans in Cargo release inventory")
    return validate(rows, report), [stamp]


def run(work, output, deadline, jobs):
    rows = json.loads((work / "selected.json").read_bytes())
    work = work / "build"
    work.mkdir()
    cpus = len(os.sched_getaffinity(0))
    artifacts = build.build(work, rows, jobs=cpus, deadline=deadline)
    original = controls.targets_from_records(artifacts["baseline"])
    changed = controls.targets_from_records(artifacts["binaries"])
    baseline = controls.manifest(original)
    instrumented = controls.manifest(changed)
    compare_inventories(rows, baseline, instrumented)
    print(f"Pristine Cargo baseline: {sum(len(b.tests) for b in original)} tests", flush=True)
    tested = controls.baseline(work, original, jobs=min(cpus, jobs * 2), timeout=deadline - time.monotonic())
    controls.verify(tested, baseline)
    if controls.manifest(original) != baseline or controls.manifest(changed) != instrumented:
        raise ValueError("Cargo executables changed during baseline")
    hints = list((output.parent / "bundles").rglob("*.json"))
    closures = {}
    history = graph.learn(rows, mutation_history.learn(output.parent.parent), closures=closures)
    result = replay.replay(work, jobs=min(cpus, jobs * 2), deadline=deadline, hints=hints,
                           history=history, observe=lambda batch: graph.record(rows, batch, closures=closures))
    data = dict(mode=MODE, inventory=fingerprint(rows), rows=rows, baseline=baseline, controls=tested,
                instrumented=instrumented, errors=artifacts["errors"], rejections=artifacts["rejections"],
                replay=result)
    (output / REPORT).write_bytes(encode(data))
    validate(rows, data)
    if controls.manifest(changed) != instrumented:
        raise ValueError("Cargo executables changed during replay")


def qualify(rows, folder, started, jobs):
    deadline = started + plan.LIMIT_SECONDS - plan.SHUTDOWN_SECONDS
    if deadline <= time.monotonic():
        raise TimeoutError("No time remaining to qualify Cargo mutation bundles")
    print(f"Bundling {len(rows)} exact Cargo replacements", flush=True)
    with tempfile.TemporaryDirectory(dir=plan.scratch_parent(), prefix="prpl-cargo-bundle.") as temp:
        work = Path(temp).resolve()
        (work / "selected.json").write_bytes(encode(rows))
        cmd = [sys.executable, "-B", Path(__file__).resolve(), work, folder, str(deadline), str(jobs)]
        status = plan.supervise(cmd, None, deadline, cwd=ROOT, operation="Cargo mutation bundles")
        if status:
            raise subprocess.CalledProcessError(status, cmd)
    return verified(folder, rows)


if __name__ == "__main__":
    run(Path(sys.argv[1]), Path(sys.argv[2]), float(sys.argv[3]), int(sys.argv[4]))
