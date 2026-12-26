"""Schedule independent packages under one supervised mutation deadline."""

from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

PASS = re.compile(r"^\s*PASS\s+\[[^]]+\]\s+\([^)]+\) (.+)$", re.M)
ROOT = Path(__file__).resolve().parents[1]
GROUP_CACHE = ROOT / "target/qualification/rust-mutations-group-cache"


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


def group_cache_key(packages, diff_path):
    h = hashlib.sha256()
    h.update(json.dumps(sorted(packages)).encode())
    prefixes = tuple(f"diff --git a/crates/{pkg}/" for pkg in sorted(packages))
    chunks = diff_path.read_text(errors="replace").split("\ndiff --git ")
    for idx, chunk in enumerate(chunks):
        text = chunk if idx == 0 else "diff --git " + chunk
        if text.startswith(prefixes):
            h.update(text.encode())
    for rel in (".cargo/mutants.toml", "scripts/mutation_nextest.toml"):
        p = ROOT / rel
        if p.is_file():
            h.update(p.read_bytes())
    return h.hexdigest()[:24]


def valid_group_out(mutants_out):
    outcomes_path, mutants_path = mutants_out / "outcomes.json", mutants_out / "mutants.json"
    missed_path, log_path = mutants_out / "missed.txt", mutants_out / "log/baseline.log"
    if not all(p.is_file() for p in (outcomes_path, mutants_path, missed_path, log_path)):
        return False
    if missed_path.read_text().strip():
        return False
    try:
        outcomes = json.loads(outcomes_path.read_bytes())
        mutants = json.loads(mutants_path.read_bytes())
        baseline(log_path.read_text(errors="replace"))
    except (ValueError, OSError):
        return False
    done = outcomes.get("caught", 0) + outcomes.get("unviable", 0)
    return (
        outcomes.get("missed", 1) == 0
        and outcomes.get("timeout", 1) == 0
        and done == len(mutants)
        and len(mutants) > 0
    )


def try_reuse_group(key, dest_worker, label):
    cached = GROUP_CACHE / key / "mutants.out"
    if not valid_group_out(cached):
        return False
    dest_out = dest_worker / "mutants.out"
    dest_worker.mkdir(parents=True, exist_ok=True)
    shutil.copytree(cached, dest_out, dirs_exist_ok=True)
    print(f"[group-cache HIT] {label} ({key})", flush=True)
    return True


def store_group(key, dest_worker):
    src = dest_worker / "mutants.out"
    if not valid_group_out(src):
        return
    dst = GROUP_CACHE / key / "mutants.out"
    tmp = GROUP_CACHE / f"{key}.tmp.{os.getpid()}"
    GROUP_CACHE.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(tmp, ignore_errors=True)
    shutil.copytree(src, tmp)
    shutil.rmtree(dst, ignore_errors=True)
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp.replace(dst)


def start_worker(index, packages, work, output, driver, jobs):
    private = work / f"worker-{index}"
    dest = output / private.name
    key = group_cache_key(packages, work / "changes.diff")
    if try_reuse_group(key, dest, f"worker-{index}:{','.join(packages)}"):
        return None
    private.mkdir()
    (private / "changes.diff").hardlink_to(work / "changes.diff")
    command = ["bash", driver, private, dest]
    command.extend("--package=" + package for package in packages)
    proc = subprocess.Popen(command, env=dict(os.environ, CARGO_MUTANTS_JOBS=str(jobs)))
    return (proc, key, dest)


def reap_workers(active):
    still, error = [], 0
    for proc, key, dest in active:
        code = proc.poll()
        if code is None:
            still.append((proc, key, dest))
        elif code == 0:
            store_group(key, dest)
        elif error == 0:
            error = code
    return still, error


def launch(work, output, groups):
    cpus = sorted(os.sched_getaffinity(0))
    driver = Path(__file__).with_name("verify_rust_mutations.sh")
    uncached = []
    for index, packages in enumerate(groups):
        dest = output / f"worker-{index}"
        key = group_cache_key(packages, work / "changes.diff")
        if not try_reuse_group(key, dest, f"worker-{index}:{','.join(packages)}"):
            uncached.append((index, packages))
    if not uncached:
        return 0
    max_active = min(2, len(uncached))
    jobs = max(1, min(4 if max_active == 1 else 2, len(cpus) // max(1, max_active * 4)))
    pending, active, first_error = uncached, [], 0
    while pending or active:
        while pending and len(active) < max_active:
            started = start_worker(*pending.pop(0), work, output, driver, jobs)
            if started is not None:
                active.append(started)
        active, err = reap_workers(active)
        if err and not first_error:
            first_error = err
        if active:
            time.sleep(0.2)
    return first_error


if __name__ == "__main__":
    root, destination = map(Path, sys.argv[1:])
    sys.exit(launch(root, destination, json.loads((root / "groups.json").read_text())))
