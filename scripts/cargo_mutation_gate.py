"""Supervised Cargo mutation builds, pristine tests and independently replayed replacements."""

from collections import Counter
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

import mutation_build as build
import mutation_bundle_controls as controls
import mutation_bundle_replay as replay
import mutation_cargo_graph as graph
import mutation_bundles
import mutation_history
import mutation_plan as plan
from release_receipts import ROOT, digest, encode, fingerprint, load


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


def coverage_hints(root):
    """Read only completed coverage reports. These names order fresh detection attempts."""
    reports = {}
    paths = root.glob("*/bundles/**/*.receipt")
    for receipt in sorted(paths, key=lambda p: p.stat().st_mtime_ns, reverse=True):
        name = receipt.relative_to(root).parts[2:]
        if name in reports:
            continue
        path = receipt.with_suffix(".json")
        try:
            if load(receipt, mutation_bundles.PURPOSE)["report"] == digest(path):
                reports[name] = path
        except (OSError, KeyError, TypeError, ValueError):
            continue
    return list(reports.values())


def run(work, output, deadline, jobs, cache_key=None):
    rows = json.loads((work / "selected.json").read_bytes())
    work = work / "build"
    work.mkdir()
    cpus = len(os.sched_getaffinity(0))
    artifacts = build.build(work, rows, jobs=min(cpus, jobs * 2), deadline=deadline)
    original = controls.targets_from_records(artifacts["baseline"])
    changed = controls.targets_from_records(artifacts["binaries"])
    baseline = controls.manifest(original)
    instrumented = controls.manifest(changed)
    compare_inventories(rows, baseline, instrumented)
    print(f"Pristine Cargo baseline: {sum(len(b.tests) for b in original)} tests", flush=True)
    closures = {}
    history = graph.learn(rows, mutation_history.learn(output.parent.parent), closures=closures)
    keys = {pkg: fingerprint([cache_key, value]) for pkg, value in closures.items()} if cache_key else None
    tested = controls.baseline(work, original, jobs=min(cpus, jobs + 1),
                               timeout=deadline - time.monotonic(), cache_key=keys)
    controls.verify(tested, baseline)
    if controls.manifest(original) != baseline or controls.manifest(changed) != instrumented:
        raise ValueError("Cargo executables changed during baseline")
    hints = coverage_hints(output.parent.parent)
    print("Replaying Cargo replacements", flush=True)
    result = replay.replay(work, jobs=min(cpus, jobs * 2), deadline=deadline, hints=hints,
                           cache_key=cache_key, pristine=baseline, controls=tested,
                           history=history, observe=lambda batch: graph.record(rows, batch, closures=closures))
    data = dict(mode=MODE, inventory=fingerprint(rows), rows=rows, baseline=baseline, controls=tested,
                instrumented=instrumented, errors=artifacts["errors"], rejections=artifacts["rejections"],
                replay=result)
    (output / REPORT).write_bytes(encode(data))
    validate(rows, data)
    if controls.manifest(changed) != instrumented:
        raise ValueError("Cargo executables changed during replay")


@contextmanager
def scratch(cache_key):
    parent = plan.scratch_parent()
    if not cache_key:
        with tempfile.TemporaryDirectory(dir=parent, prefix="prpl-cargo-bundle.") as temp:
            yield Path(temp).resolve()
        return
    # Cargo embeds absolute paths. Keep the path stable, never reuse the contents.
    path = Path(parent or tempfile.gettempdir()).resolve() / (
        f"prpl-cargo-bundle-{os.getuid()}-{fingerprint(str(ROOT))[:16]}")
    path.mkdir(mode=0o700)
    try:
        yield path
    finally:
        shutil.rmtree(path)


def qualify(rows, folder, started, jobs, *, cache_key=None):
    deadline = started + plan.LIMIT_SECONDS - plan.SHUTDOWN_SECONDS
    if deadline <= time.monotonic():
        raise TimeoutError("No time remaining to qualify Cargo mutation bundles")
    print(f"Bundling {len(rows)} exact Cargo replacements", flush=True)
    with scratch(cache_key) as work:
        (work / "selected.json").write_bytes(encode(rows))
        cmd = [sys.executable, "-B", Path(__file__).resolve(), work, folder, str(deadline), str(jobs), cache_key or ""]
        status = plan.supervise(cmd, None, deadline, cwd=ROOT, operation="Cargo mutation bundles")
        if status:
            raise subprocess.CalledProcessError(status, cmd)
    return verified(folder, rows)


if __name__ == "__main__":
    run(Path(sys.argv[1]), Path(sys.argv[2]), float(sys.argv[3]), int(sys.argv[4]), sys.argv[5] or None)
