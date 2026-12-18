"""Measure standalone native builds against the exact alpha review input."""

import hashlib
import os
import statistics
import subprocess
import time
from pathlib import Path

FIXTURE = Path("openspec/changes/deliver-prpl-beta/review/fixtures.md")
ROUNDS = 10
LIMIT_NS = 150_000_000


def expected(multiplier):
    value, hits = 1, 0
    for _ in range(100_000):
        value = value * multiplier % 2147483647
        hits += value % 7 == 0
    return f"{value + hits}\n".encode()


def sample(compiler, cwd, folder, source, multiplier):
    (cwd / "edited.prpl").write_text(source.replace("48271", str(multiplier)))
    env = dict(os.environ, PRPL_CACHE_DIR=str(folder), PRPL_NO_CACHE="0", ZIG_GLOBAL_CACHE_DIR=str(cwd / "zig"))
    start = time.perf_counter_ns()
    subprocess.run([compiler, "build", "edited.prpl", "-o", "editPRPL"], cwd=cwd,
                            env=env, capture_output=True, timeout=180, check=True)
    elapsed = time.perf_counter_ns() - start
    result = subprocess.run([cwd / "editPRPL", "xxxxxxxxxx"], cwd=cwd, capture_output=True, check=True)
    if result.stdout != expected(multiplier) or result.stderr:
        raise ValueError(f"Incorrect compiled result for multiplier {multiplier}: {result}")
    return elapsed


def compare(root, work, baseline, candidate):
    fixture = (root / FIXTURE).read_text().split("### math.prpl\n\n```prpl\n")[1].split("\n```")[0]
    if fixture.count("48271") != 1:
        raise ValueError("The benchmark fixture must contain one editable multiplier")
    report = {"fixture_sha256": hashlib.sha256(fixture.encode()).hexdigest(), "limit_ns": LIMIT_NS}
    tools = {"baseline": baseline, "candidate": candidate}
    for name in tools:
        directory = work / name
        directory.mkdir()
        report[name] = {"cold_ns": [], "edited_ns": []}
        sample(tools[name], directory, directory / "warmup", fixture, 48271)
    for index in range(ROUNDS):
        order = list(tools) if index % 2 == 0 else list(reversed(tools))
        for name in order:
            directory = work / name
            cache = directory / f"cache-{index}"
            report[name]["cold_ns"].append(sample(tools[name], directory, cache, fixture, 48271))
            elapsed = sample(tools[name], directory, cache, fixture, 48272 + index)
            report[name]["edited_ns"].append(elapsed)
    report["median_edited_ns"] = statistics.median(report["candidate"]["edited_ns"])
    return report
