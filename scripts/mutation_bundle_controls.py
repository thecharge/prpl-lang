"""Qualify every pristine Cargo test target before replaying bundled mutations."""

from concurrent.futures import ThreadPoolExecutor, as_completed
import json
import math
from pathlib import Path
import re
import tempfile
import time
import tomllib

import mutation_build as build
import mutation_replay as replay
import release_receipts as receipts
from release_receipts import digest

PURPOSE = "cargo-pristine-target-v1"


def targets_from_records(records):
    """Keep empty test harnesses too. The run checks the exact scratch root."""
    targets = []
    for record in records:
        path = Path(record["path"])
        target = next((p for p in path.parents if p.name == "target"), None)
        if target is None:
            raise ValueError("Missing Cargo target directory")
        targets.append(replay.checked_binary(target.parent, record))
    if not targets or len(set(t.key for t in targets)) != len(targets):
        raise ValueError("Missing or repeated Cargo target")
    if len(set(t.path for t in targets)) != len(targets):
        raise ValueError("Repeated Cargo test executable")
    return sorted(targets, key=lambda t: t.key)


def manifest(targets):
    return [dict(target="/".join(t.key), sha256=digest(t.path), tests=sorted(t.tests))
            for t in sorted(targets, key=lambda t: t.key)]


def matches(pattern, value):
    return isinstance(value, str) and re.fullmatch(pattern, value)


def validate_entry(entry):
    if not isinstance(entry, dict) or set(entry) != {"target", "sha256", "tests"}:
        raise ValueError("Invalid baseline manifest fields")
    if not matches(r"[\w-]+/[\w-]+/[\w-]+", entry["target"]):
        raise ValueError("Invalid baseline target")
    if not matches(r"[0-9a-f]{64}", entry["sha256"]):
        raise ValueError("Invalid baseline executable digest")
    tests = entry["tests"]
    if not isinstance(tests, list) or not all(matches(r"[\w:]+", name) for name in tests):
        raise ValueError("Invalid baseline test names")
    if tests != sorted(set(tests)):
        raise ValueError("Repeated or unordered baseline tests")


def validate_manifest(manifest):
    if not isinstance(manifest, list) or not manifest:
        raise ValueError("Missing baseline inventory")
    for entry in manifest:
        validate_entry(entry)
    labels = [entry["target"] for entry in manifest]
    if labels != sorted(set(labels), key=lambda label: label.split("/")):
        raise ValueError("Repeated or unordered baseline target")
    packages = {label.split("/")[0] for label in labels}
    if packages != {row["target"].split("/")[0] for row in manifest if row["tests"]}:
        raise ValueError("No baseline tests for selected package")


def verify(report, manifest):
    """Verify normalized evidence even after the private build has been removed."""
    validate_manifest(manifest)
    expected = [dict(row, passed=len(row["tests"])) for row in manifest]
    if report != expected or any(type(row["passed"]) is not int for row in report):
        raise ValueError("Incomplete or changed pristine test results")
    return sum(row["passed"] for row in report)


def remaining(deadline):
    seconds = deadline - time.monotonic()
    if seconds <= 0:
        raise ValueError("Pristine baseline deadline expired")
    return seconds


def check_empty(proc):
    lines = proc.stdout.decode().strip().splitlines()
    if proc.returncode or lines[:-1] != ["running 0 tests", ""]:
        raise ValueError("Invalid empty test harness")
    summary = replay.SUMMARY.fullmatch(lines[-1])
    if not summary or summary.groups() != ("ok", "0", "0", "0"):
        raise ValueError("Unexpected empty harness summary")


def run_target(work, binary, env, deadline):
    command = [binary.path, "--format=pretty", "--color=never", "--test-threads=1", "--include-ignored"]
    cwd = work / "source/crates" / binary.package
    with tempfile.TemporaryDirectory(dir=work, prefix="pristine-") as directory:
        marker = Path(directory) / "activation"
        child = dict(env, TMPDIR=directory, PRPL_RUST_ACTIVATION=str(marker))
        proc = replay.execute(command, cwd, child, remaining(deadline))
        try:
            replay.witness(marker, None)
            if not binary.tests:
                check_empty(proc)
            elif failures := replay.parse_output(proc, binary.tests, 0):
                raise ValueError(f"Failed tests: {failures}")
        except ValueError as error:
            detail = (proc.stdout[-2400:] + proc.stderr[-1000:]).decode(errors="replace").strip()
            raise ValueError(f"{'/'.join(binary.key)}: {error}: {detail}") from error
    return len(binary.tests)


def check_artifacts(work, targets, env, deadline):
    source = work / "source"
    packages = {r["package"] for r in json.loads((work / "inventory.json").read_bytes())}
    cargo = (work / "baseline.jsonl").read_text()
    paths = build.binaries(cargo, source, work / "target/baseline", packages)
    if paths != {t.key: t.path for t in targets} or len(paths) != len(targets):
        raise ValueError("Pristine binaries differ from Cargo artifacts")
    actual = build.test_inventory(paths, source, env, deadline=deadline)
    if actual != {t.key: sorted(t.tests) for t in targets}:
        raise ValueError("Pristine tests differ from libtest inventory")


def priorities():
    policy = Path(__file__).with_name("mutation_baseline.toml")
    rules = tomllib.loads(policy.read_text())["profile"]["default"]["overrides"]
    for rule in rules:
        pattern = rule["filter"].removeprefix("test(").removesuffix(")")
        if pattern.startswith("="):
            pattern = "^" + re.escape(pattern[1:]) + "$"
        elif pattern.startswith("/") and pattern.endswith("/"):
            pattern = pattern[1:-1]
        else:
            raise ValueError("Unknown Cargo baseline scheduling rule")
        yield re.compile(pattern), rule["priority"]


def authenticated(path, expected):
    try:
        stored = receipts.load(path, PURPOSE)
        return receipts.encode(stored) == receipts.encode(expected)
    except (OSError, KeyError, ValueError, TypeError):
        return False


def run_control(work, binary, env, deadline, identity, entry):
    if identity is None:
        return run_target(work, binary, env, deadline)
    remaining(deadline)
    key, companions = identity
    expected = dict(key=key, control=dict(entry, passed=len(binary.tests)))
    path = receipts.CACHE / PURPOSE / (receipts.fingerprint(expected) + ".json")
    if authenticated(path, expected):
        return len(binary.tests)
    passed = run_target(work, binary, env, deadline)
    remaining(deadline)
    if type(passed) is not int or passed != len(binary.tests) or manifest([binary]) != [entry]:
        raise ValueError("Changed or incomplete pristine control")
    if any(digest(path) != stamp for path, stamp in companions.items()):
        raise ValueError("Cargo companion executable changed during baseline")
    receipts.seal(path, PURPOSE, expected)
    return passed


def companion_paths(work, *, instrumented=False):
    """Only the final successful Cargo test invocation owns companion binaries."""
    phase = "bundled-tests" if instrumented else "baseline"
    target = work / ("target" if instrumented else "target/baseline")
    paths = {}
    for line in (work / f"{phase}.jsonl").read_text().splitlines():
        record = json.loads(line)
        if not record.get("executable") or record["profile"]["test"]:
            continue
        manifest_path = Path(record["manifest_path"])
        package = manifest_path.parent.name
        path = Path(record["executable"])
        build.check_executable(path, manifest_path, work / "source", target, package)
        if (path.parent != target / "debug" or path.name != record["target"]["name"]
                or path in paths.get(package, ())):
            raise ValueError("Unexpected Cargo companion executable")
        paths.setdefault(package, []).append(path)
    return paths


def identities(work, targets, cache_key):
    paths = companion_paths(work)
    result = {}
    for package in {binary.package for binary in targets}:
        key = cache_key.get(package) if isinstance(cache_key, dict) else cache_key
        if not isinstance(key, str) or not key.strip():
            raise ValueError("Invalid pristine cache identity")
        companions = {path: digest(path) for path in paths.get(package, [])}
        token = receipts.fingerprint([key, {path.name: stamp for path, stamp in companions.items()}])
        result[package] = token, companions
    return result


def run_all(work, targets, env, deadline, jobs, cache_key=None):
    rules = list(priorities())
    keys, entries = {}, {}
    if cache_key is not None:
        keys = identities(work, targets, cache_key)
        entries = {row["target"]: row for row in manifest(targets)}
        # Initialize the local key once before parallel workers write receipts.
        receipts.private_key(True)

    def priority(binary):
        rank = max((value for pattern, value in rules if any(map(pattern.search, binary.tests))), default=0)
        return rank, len(binary.tests)

    counts = {}
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        pending = {pool.submit(run_control, work, binary, env, deadline, keys.get(binary.package),
                               entries.get("/".join(binary.key))): binary.key
                   for binary in sorted(targets, key=priority, reverse=True)}
        try:
            for future in as_completed(pending):
                counts[pending[future]] = future.result()
                if len(counts) % 20 == 0:
                    print(f"Pristine Cargo targets passed {len(counts)}/{len(targets)}", flush=True)
        except BaseException as error:
            for future in pending:
                future.cancel()
            print(f"Cargo baseline interrupted after {len(counts)} targets: {error}", flush=True)
            raise
    if cache_key is not None and keys != identities(work, targets, cache_key):
        raise ValueError("Cargo companion executable changed during baseline")
    return [counts[binary.key] for binary in targets]


def baseline(work, targets, *, jobs, timeout, cache_key=None):
    """Run all tests without name filters. Bound the complete pass by the remaining budget."""
    if type(jobs) is not int or jobs < 1 or not math.isfinite(timeout) or timeout <= 0:
        raise ValueError("Invalid baseline resources")
    deadline = time.monotonic() + timeout
    work = Path(work).resolve(strict=True)
    targets = sorted(targets, key=lambda t: t.key)
    env = build.build_env(work, 1)
    env["CARGO_TARGET_DIR"] = str(work / "target/baseline")
    for key in ("RUST_TEST_NOCAPTURE", "RUST_TEST_SHUFFLE", "RUST_TEST_THREADS", "RUST_TEST_TIME_UNIT"):
        env.pop(key, None)
    before = manifest(targets)
    validate_manifest(before)
    check_artifacts(work, targets, env, deadline)
    counts = run_all(work, targets, env, deadline, jobs, cache_key)
    report = [dict(row, passed=count) for row, count in zip(before, counts, strict=True)]
    verify(report, manifest(targets))
    remaining(deadline)
    return report
