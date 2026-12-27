"""Confirm each buildable Cargo replacement in fresh, activation-checked processes."""

from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor, as_completed
from copy import deepcopy
import json
import math
from pathlib import Path
import re
from threading import Event
import time

import mutation_replay as runner
import mutation_cargo_cache as cache
from mutation_bundle_controls import manifest, validate_entry
from release_receipts import fingerprint


def hint_index(paths):
    """Test names guide scheduling only. Never copy a detection from another campaign."""
    index = defaultdict(lambda: defaultdict(list))
    for path in paths:
        for source, file in json.loads(Path(path).read_bytes())["files"].items():
            for record in file["mutants"]:
                line = record["location"]["start"]["line"]
                covered = set(record.get("coveredBy") or ())
                killed = covered.intersection(record.get("killedBy") or ())
                index[source][line].append((killed, covered))
    return index


def near(row, index):
    line = row["span"]["start"]["line"]
    span = (row.get("function") or {}).get("span", row["span"])
    first, last = span["start"]["line"], span.get("end", span["start"])["line"]
    exact, related, covered = set(), set(), set()
    locations = index.get(row["file"], {})
    for location, records in locations.items():
        if first <= location <= last or location == line:
            for hits, names in records:
                (exact if location == line else related).update(hits)
                covered.update(names)
    neighbours = set()
    if not covered:
        for location in sorted(locations, key=lambda x: abs(x - line))[:3]:
            for hits, _ in locations[location]:
                neighbours.update(hits)
    return exact, related, covered, neighbours


def cargo_name(binary):
    if binary.kind == "bin":
        return f"{binary.package}::bin/{binary.name}"
    if binary.kind == "test":
        return f"{binary.package}::{binary.name}"
    return binary.package


def rank(binary, test, local_tests, previous, nearby, words):
    unit = binary.kind != "test"
    names = {f"{binary.name}::{test}"}
    if unit:
        names.add(test)
    known = list(previous) == [cargo_name(binary), test]
    exact, related, covered, neighbour = (not names.isdisjoint(group) for group in nearby)
    direct = test in local_tests
    overlap = len(words.intersection(re.findall(r"[a-z0-9]+", test.lower())))
    # Prefer recorded witnesses and coverage. Within a tier, prioritize tests
    # whose names mention the affected symbol, then unit cases.
    return (not known, not exact, not related, not covered, not direct, not neighbour,
            -overlap, not unit, binary.key, test)


def candidates(row, targets, index, history):
    source, line = row["file"], str(row["span"]["start"]["line"])
    previous = history.get(source, {}).get(line, {}).get(row.get("replacement"), ())
    previous = history.get("row:" + fingerprint(row), previous)
    nearby = near(row, index)
    symbol = (row.get("function") or {}).get("function_name", "")
    words = set(re.findall(r"[a-z0-9]{3,}", symbol.lower()))
    choices = []
    for binary in targets:
        if binary.package != row["package"]:
            continue
        direct, _ = runner.related(binary, source, set())
        for test in binary.tests:
            score = rank(binary, test, direct, previous, nearby, words)
            choices.append((score, binary, test))
    return [(b, t) for _, b, t in sorted(choices)]


def run(work, binary, test, deadline, number=None):
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise ValueError("Cargo mutation replay deadline reached")
    attempt = runner.attempt(work, binary, [test], remaining, number)
    if "error" in attempt:
        raise ValueError(f"{binary.key} {test} case {number}: {attempt['error']}")
    return attempt


def detect(work, number, row, choices, hashes, deadline, stopped):
    started = time.monotonic()
    reached = False
    for tried, (binary, test) in enumerate(choices, 1):
        if stopped.is_set():
            raise ValueError("Cargo mutation replay cancelled")
        # Try the predicted detector immediately between clean controls.
        # Probe each fallback once before committing to its four fresh runs.
        baseline = run(work, binary, test, deadline) if tried == 1 else None
        trial = run(work, binary, test, deadline, number)
        reached |= trial["activated"]
        if not trial["failures"]:
            continue
        target = "/".join(binary.key)
        if baseline is None:
            baseline = run(work, binary, test, deadline)
            trial = run(work, binary, test, deadline, number)
        confirmation = run(work, binary, test, deadline, number)
        recovery = run(work, binary, test, deadline)
        result = dict(id=number, name=row["name"], target=target, sha256=hashes[target], test=test,
                      baseline=baseline, trial=trial, confirmation=confirmation, recovery=recovery,
                      tried=tried, seconds=time.monotonic() - started)
        check_trials(result)
        return result
    raise ValueError(f"Uncaught Cargo replacement {number}: {row['name']} (activated={reached})")


def publish_batch(batch, observe):
    if batch and observe is not None:
        completed = deepcopy(batch)
        batch.clear()
        observe(completed)
    else:
        batch.clear()


def collect(ids, jobs, confirm, observe):
    """Deliver scheduling data as cases finish. Only a complete replay can qualify."""
    stopped = Event()
    detected, batch = [], []
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        pending = {pool.submit(confirm, number, stopped): number for number in ids}
        try:
            for future in as_completed(pending):
                result = future.result()
                detected.append(result)
                batch.append(result)
                if len(batch) == 25:
                    publish_batch(batch, observe)
                    print(f"Confirmed {len(detected)}/{len(ids)} Cargo replacements", flush=True)
        except BaseException as error:
            stopped.set()
            for future in pending:
                future.cancel()
            print(f"Cargo replay interrupted after {len(detected)}/{len(ids)}: {error}", flush=True)
            raise
        finally:
            publish_batch(batch, observe)
    return sorted(detected, key=lambda result: result["id"])


def confirmed(cases, ids, jobs, confirm, observe, artifacts, initial,
              cache_key, pristine, controls):
    if cache_key is None:
        return collect(ids, jobs, confirm, observe), []
    index = target_index(initial, {row["package"] for row in cases.values()})

    def validate(result):
        check_result(cases[result["id"]], result, index, math.inf)

    evidence = cache.Evidence(cache_key, cases, ids, pristine, controls, initial, artifacts.companions, validate)
    previous = evidence.load()
    remaining = [number for number in ids if number not in previous]
    print(f"Authenticated {len(previous)}/{len(ids)} prior Cargo detections", flush=True)

    def checkpoint(records):
        artifacts.check()
        evidence.store(records)
        if observe is not None:
            observe(records)

    fresh = collect(remaining, jobs, confirm, checkpoint)
    all_results = [*previous.values(), *fresh]
    return sorted(all_results, key=lambda record: record["id"]), sorted(previous)


def replay(work, *, jobs, deadline, hints=(), history=None, observe=None,
           cache_key=None, pristine=None, controls=None):
    start = time.monotonic()
    if type(jobs) is not int or jobs < 1 or not math.isfinite(deadline) or deadline <= start:
        raise ValueError("Invalid Cargo replay jobs or deadline")
    work = Path(work).resolve(strict=True)
    cases, rejected, _ = runner.inventory(work)
    entries = json.loads((work / "binaries.json").read_bytes())["binaries"]
    targets = [runner.checked_binary(work, item) for item in entries]
    artifacts = cache.Artifacts(work, targets)
    initial = manifest(targets)
    hashes = {item["target"]: item["sha256"] for item in initial}
    index = hint_index(hints)

    def confirm(number, stopped):
        row = cases[number]
        order = candidates(row, targets, index, history or {})
        try:
            return detect(work, number, row, order, hashes, deadline, stopped)
        except ValueError as error:
            raise ValueError(f"Cargo replacement {number}: {row['name']}: {error}") from error

    ids = sorted(cases.keys() - rejected.keys())
    detected, reused = confirmed(cases, ids, jobs, confirm, observe, artifacts, initial,
                                 cache_key, pristine, controls)
    if (manifest(targets) != initial or cache.companion_manifest(work) != artifacts.companions
            or time.monotonic() >= deadline):
        raise ValueError("Changed test executable or expired Cargo replay deadline")
    artifacts.check()
    rows = list(cases.values())
    report = dict(inventory=fingerprint(rows), targets=initial, companions=artifacts.companions, rejected=sorted(rejected),
                  detected=detected, reused=reused, seconds=time.monotonic() - start)
    verified(rows, report)
    return report


def duration(record):
    seconds = record["seconds"]
    if type(seconds) not in (int, float) or not math.isfinite(seconds) or seconds <= 0:
        raise ValueError("Missing or invalid execution duration")
    return seconds


def check_trials(record):
    elapsed = 0
    for phase in ("baseline", "trial", "confirmation", "recovery"):
        observation = record[phase]
        active = phase in ("trial", "confirmation")
        if (set(observation) != {"activated", "failures", "seconds"}
                or observation["activated"] is not active
                or observation["failures"] != ([record["test"]] if active else [])):
            raise ValueError(f"Invalid Cargo replacement {phase} for {record['name']}")
        elapsed += duration(observation)
    if duration(record) + 0.000002 < elapsed:
        raise ValueError("Inconsistent replacement duration")


def target_index(entries, packages):
    index = {}
    seen = set()
    for item in entries:
        validate_entry(item)
        label, tests = item["target"], item["tests"]
        if label in index:
            raise ValueError("Duplicate executable target")
        package = label.split("/")[0]
        if package not in packages:
            raise ValueError("Unexpected executable package")
        if tests:
            seen.add(package)
        index[label] = item
    if seen != packages:
        raise ValueError("Missing package tests")
    return index


def check_result(row, result, targets, elapsed):
    executable = targets.get(result["target"])
    if (not executable or result["target"].split("/")[0] != row["package"]
            or result["name"] != row["name"] or result["sha256"] != executable["sha256"]
            or result["test"] not in executable["tests"]):
        raise ValueError("Wrong detector or replacement identity")
    if type(result["tried"]) is not int or result["tried"] < 1 or duration(result) > elapsed:
        raise ValueError("Invalid detector attempts or duration")
    check_trials(result)


def verified(rows, payload):
    """Check all sealed observations. The caller verifies rustc diagnostics for rejected IDs."""
    cases = dict(enumerate(rows, 1))
    runner.validate(cases)
    if payload["inventory"] != fingerprint(rows):
        raise ValueError("Changed Cargo replacement inventory")
    elapsed = duration(payload)
    packages = {row["package"] for row in rows}
    targets = target_index(payload["targets"], packages)
    cache.validate_companions(payload.get("companions"), packages)
    rejected = payload["rejected"]
    if not isinstance(rejected, list) or any(type(n) is not int for n in rejected):
        raise ValueError("Invalid rejected IDs")
    ids = [record["id"] for record in payload["detected"]]
    if (any(type(n) is not int for n in ids)
            or sorted(ids + rejected) != list(cases)):
        raise ValueError("Incomplete or duplicate Cargo replacement IDs")
    reused = checked_reuse(payload.get("reused", []), ids)
    for result in payload["detected"]:
        # A previous execution's verified duration can exceed this replay's wall time.
        limit = math.inf if result["id"] in reused else elapsed
        check_result(cases[result["id"]], result, targets, limit)
    return len(cases)


def checked_reuse(reused, ids):
    if not isinstance(reused, list) or any(type(n) is not int for n in reused):
        raise ValueError("Invalid cached Cargo replacement IDs")
    if reused != sorted(set(reused)) or not set(reused).issubset(ids):
        raise ValueError("Repeated or unknown cached Cargo replacement")
    return set(reused)
