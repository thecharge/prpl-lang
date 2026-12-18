"""Validate each comparison and the mixed workload before accepting a local receipt."""

import json
import math
from pathlib import Path
import re

from release_receipts import digest
from vector_evidence import verify_winners

FILTERS = ("100", "10", "1")
LARGE_MIN_KIB = 16 * 1024 * 1024
SAMPLE = re.compile(r"elapsed_s (\d+) queries (\d+) upserts (\d+) payloads (\d+) snapshots (\d+) VmRSS_KiB (\d+)")


def available_kib():
    for line in Path("/proc/meminfo").read_text().splitlines():
        if line.startswith("MemAvailable:"):
            return int(line.split()[1])
    raise ValueError("Missing live host memory measurement")


def validate_soak(path):
    lines = path.read_text().splitlines()
    samples = [tuple(map(int, match.groups())) for line in lines if (match := SAMPLE.fullmatch(line))]
    if len(samples) < 16 or len(samples) != len(lines)-1 or not lines[-1].startswith("Mixed soak passed:"):
        raise ValueError("Incomplete soak transcript")
    validate_samples(samples)
    return samples


def validate_samples(samples):
    elapsed, queries, writes, updates, backups, _ = samples[-1]
    if elapsed < 900 or queries < 50000 or writes < 10 or writes != updates or backups < 15:
        raise ValueError("Missing sustained mixed workload")
    if samples[0][0] != 0 or any(not 0 <= b[0]-a[0] <= 61 for a,b in zip(samples,samples[1:])):
        raise ValueError("Missing minute samples")
    if any(any(x > y for x, y in zip(a[1:5], b[1:5])) for a, b in zip(samples, samples[1:])):
        raise ValueError("Workload counters went backwards")
    validate_retention(samples)


def validate_retention(samples):
    retained = samples[-1][-1]
    warm = next((row for row in samples if row[1] == 10000 and row[2] == row[3]), None)
    if not warm or any(row[-1] <= 0 for row in samples) or retained > warm[-1] * 1.05:
        raise ValueError("Invalid live memory or excess retention")


def validate_scoreboard(path, dataset):
    rows = json.loads(path.read_bytes())
    required = {(engine, target, clients) for engine in ("prpl", "qdrant")
                for target in (0.95, 0.99) for clients in (1, 100)}
    for row in rows:
        key = (row["name"].removesuffix("-rest-sq8-m64-ef512"), row["target"], row["parallel"])
        if key not in required or row["dataset"] != dataset or not row["target"] <= row["recall"] <= 1:
            raise ValueError("Invalid matched comparison")
        for field in ("upload","peakKiB","rps","mean_time","p95_time","p99_time"):
            if not math.isfinite(row[field]) or row[field] <= 0:
                raise ValueError("Missing measured comparison metric")
        if row["p95_time"] > row["p99_time"]:
            raise ValueError("Inverted latency percentiles")
        required.remove(key)
    if required:
        raise ValueError("Incomplete matched comparison")
    verify_winners(path.parent, dataset, rows)


def reports(directory):
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError("Missing or redirected comparison")
    paths = list(directory.rglob("*"))
    if any(path.is_symlink() for path in paths):
        raise ValueError("Redirected result")
    validate_soak(directory / "soak.log")
    memory = int((directory / "available-kib").read_text())
    if memory <= 0:
        raise ValueError("Missing capacity evidence")
    cases = {"100K": "dbpedia-openai-100K-1536-angular"}
    cases.update({k: f"prpl-dbpedia-100k-{k}-per-1000" for k in FILTERS})
    if memory >= LARGE_MIN_KIB:
        cases["1M"] = "dbpedia-openai-1M-1536-angular"
    for label, dataset in cases.items():
        folder = directory / label
        validate_scoreboard(folder / "scoreboard.json", dataset)
        if len(list(folder.glob("*.json"))) != 13:
            raise ValueError("Incomplete benchmark reports")
    return {str(path.relative_to(directory)): digest(path) for path in paths if path.is_file()}
