"""Schedule independent packages under one supervised mutation deadline."""

from collections import Counter
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

# A second wave would start another cold Cargo target and another baseline
# after the native suites finish. Assign all packages to the available groups.
MAX_ACTIVE_GROUPS = 2
PASS = re.compile(r"^\s*PASS\s+\[[^]]+\]\s+\([^)]+\) (.+)$", re.M)


def baseline(log):
    tests = Counter(PASS.findall(log))
    summary = re.search(r"Summary\s+\[[^]]+\] (\d+) tests? run: (\d+) passed.*\b0 skipped\b", log)
    if not tests or not summary or summary.groups() != (str(tests.total()),) * 2:
        raise ValueError("Missing tests or skipped baseline")
    return tests


def partition(rows, jobs, available):
    counts = Counter(row["package"] for row in rows)
    size = min(MAX_ACTIVE_GROUPS, jobs, available, len(counts))
    if size < 1:
        raise ValueError("Missing packages or worker slots")
    groups = [[] for _ in range(size)]
    loads = [0] * size
    # Account for the native compilation baselines as well as mutation count.
    # The combined CLI/C11 baseline occupied 718s on four cores in alpha.7.
    # These are scheduling weights only. All packages still run their full baseline.
    startup = {"prpl-cli": 110, "prpl-backend-c11": 70}
    costs = {name: count + startup.get(name, 0) for name, count in counts.items()}
    # These two suites compile native programs even for a one-line Rust change.
    # Give them the first two available groups before balancing the remaining work.
    for package in sorted(counts, key=lambda name: (name not in startup, -costs[name], name)):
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


def start_worker(index, packages, work, output, driver, jobs, budget, native):
    private = work / f"worker-{index}"
    private.mkdir()
    (private / "changes.diff").hardlink_to(work / "changes.diff")
    command = ["bash", driver, private, output / private.name]
    command.extend("--package=" + package for package in packages)
    env = dict(os.environ, CARGO_MUTANTS_JOBS=str(jobs), PRPL_MUTATION_CPUS=str(budget), **native)
    return subprocess.Popen(command, env=env)


def launch(work, output, groups, native=None):
    cpus = len(os.sched_getaffinity(0))
    driver = Path(__file__).with_name("verify_rust_mutations.sh")
    max_active = min(MAX_ACTIVE_GROUPS, len(groups), cpus)
    if not max_active:
        raise ValueError("Missing groups or worker slots")
    budget = cpus // max_active
    jobs = max(1, min(4, budget // 2))
    # Each worker owns a complete incremental target. Leave room for native
    # fixtures and linking when using a small RAM filesystem.
    free = shutil.disk_usage(work).free
    jobs = min(jobs, max(1, free // (max_active * 4 * 1024**3)))
    pending, active, first_error = list(enumerate(groups)), [], 0
    while pending or active:
        while pending and len(active) < max_active:
            active.append(start_worker(*pending.pop(0), work, output, driver, jobs, budget, native or {}))
        for worker in active.copy():
            code = worker.poll()
            if code is not None:
                active.remove(worker)
                if code and not first_error:
                    first_error = code
                    pending.clear()
        if active:
            time.sleep(0.2)
    return first_error


if __name__ == "__main__":
    from mutation_native import with_native_build

    root, destination = map(Path, sys.argv[1:])
    groups = json.loads((root / "groups.json").read_text())
    sys.exit(with_native_build(root, lambda native: launch(root, destination, groups, native)))
