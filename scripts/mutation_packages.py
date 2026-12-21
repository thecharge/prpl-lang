"""Schedule independent packages under one supervised mutation deadline."""

from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess
import sys

PASS = re.compile(r"^\s*PASS\s+\[[^]]+\]\s+\([^)]+\) (.+)$", re.M)


def baseline(log):
    tests = Counter(PASS.findall(log))
    summary = re.search(r"Summary\s+\[[^]]+\] (\d+) tests? run: (\d+) passed.*\b0 skipped\b", log)
    if not tests or not summary or summary.groups() != (str(tests.total()),) * 2:
        raise ValueError("Missing tests or skipped baseline")
    return tests


def partition(rows, jobs, available):
    counts = Counter(row["package"] for row in rows)
    size = min(jobs, available, len(counts))
    if size < 1:
        raise ValueError("Missing packages or worker slots")
    groups = [[] for _ in range(size)]
    loads = [0] * size
    # Account for the native compilation baselines as well as mutation count.
    # The combined CLI/C11 baseline occupied 718s on four cores in alpha.7.
    # These are scheduling weights only. All packages still run their full baseline.
    startup = {"prpl-cli": 110, "prpl-backend-c11": 70}
    costs = {name: count + startup.get(name, 0) for name, count in counts.items()}
    for package in sorted(counts, key=lambda name: (-costs[name], name)):
        if not re.fullmatch(r"[\w-]+", package):
            raise ValueError("Invalid package name")
        lane = loads.index(min(loads))
        groups[lane].append(package)
        loads[lane] += costs[package]
    return groups


def reports(output, groups, check, digest):
    assignments = [name for group in groups for name in group]
    if not assignments or len(set(assignments)) != len(assignments):
        raise ValueError("Missing or repeated mutation packages")
    selected = Counter()
    evidence = []
    for index, packages in enumerate(groups):
        folder = output / f"worker-{index}" / "mutants.out"
        hashes = check(folder)
        rows = json.loads((folder / "mutants.json").read_bytes())
        if set(packages) != {row["package"] for row in rows}:
            raise ValueError("Mutation worker package mismatch")
        selected.update(row["name"] for row in rows)
        log = folder / "log/baseline.log"
        tests = baseline(log.read_text(errors="replace"))
        evidence.append(dict(reports=list(hashes), baseline=digest(log), tests=tests.total()))
    return selected, evidence


def launch(work, output, groups):
    cpus = sorted(os.sched_getaffinity(0))
    driver = Path(__file__).with_name("verify_rust_mutations.sh")
    children = []
    for index, packages in enumerate(groups):
        private = work / f"worker-{index}"
        private.mkdir()
        (private / "changes.diff").hardlink_to(work / "changes.diff")
        group_cpus = cpus[index::len(groups)]
        slots = ",".join(map(str, group_cpus))
        # Give each concurrent Cargo process two build slots where available.
        # One process per core congested the shared registry lock during nextest.
        worker_jobs = str(max(1, len(group_cpus) // 2))
        command = ["taskset", "--cpu-list", slots, "bash", driver, private, output / private.name]
        command.extend("--package=" + package for package in packages)
        children.append(subprocess.Popen(command, env=dict(os.environ, CARGO_MUTANTS_JOBS=worker_jobs)))
    statuses = [child.wait() for child in children]
    return next((code for code in statuses if code), 0)


if __name__ == "__main__":
    root, destination = map(Path, sys.argv[1:])
    sys.exit(launch(root, destination, json.loads((root / "groups.json").read_text())))
