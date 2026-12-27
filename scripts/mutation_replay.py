"""Replay a diagnostic Rust bundle without building or issuing qualification receipts.

Run against private scratch from mutation_build.py. Each case gets one libtest
process. Named historical detections only guide scheduling. A miss in this
limited selection does not imply that the entire workspace missed a mutation.
"""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time

from mutation_build import build_env
from mutation_schemata import valid_rejection, validate
from release_receipts import digest


@dataclass(frozen=True)
class Binary:
    package: str
    kind: str
    name: str
    path: Path
    tests: tuple[str, ...]

    @property
    def key(self):
        return self.package, self.kind, self.name


def checked_binary(work, entry):
    binary = Binary(entry["package"], entry["kind"], entry["name"],
                    Path(entry["path"]), tuple(entry["tests"]))
    path = binary.path
    if (path.resolve() != path or not path.is_relative_to(work / "target")
            or not path.is_file() or not os.access(path, os.X_OK)):
        raise ValueError(f"Unexpected test executable {path}")
    if not all(re.fullmatch(r"[\w-]+", part) for part in binary.key):
        raise ValueError(f"Invalid target {binary.key}")
    if not isinstance(entry["tests"], list) or not all(
            re.fullmatch(r"[\w:]+", name) for name in binary.tests):
        raise ValueError("Invalid test list")
    if len(set(binary.tests)) != len(binary.tests):
        raise ValueError("Duplicate named test")
    return binary


def checked_cases(rows, artifacts):
    if not isinstance(rows, list):
        raise ValueError("Expected the ordered Cargo inventory")
    cases = dict(enumerate(rows, 1))
    validate(cases)
    active = artifacts["active"]
    errors = artifacts["errors"]
    if any(type(n) is not int for n in active) or len(active) != len(set(active)):
        raise ValueError("Invalid active IDs")
    if not all(re.fullmatch(r"[1-9]\d*", k) and valid_rejection(v) for k, v in errors.items()):
        raise ValueError("Invalid compiler rejection")
    rejected = {int(k): v for k, v in errors.items()}
    if set(active) & rejected.keys() or set(active) | rejected.keys() != cases.keys():
        raise ValueError("Missing or repeated mutation IDs")
    return cases, rejected


def checked_targets(work, artifacts, rows):
    targets = [checked_binary(work, item) for item in artifacts["binaries"]]
    if len({t.key for t in targets}) != len(targets) or len({t.path for t in targets}) != len(targets):
        raise ValueError("Duplicate test artifact")
    if {t.package for t in targets if t.tests} != {row["package"] for row in rows}:
        raise ValueError("Package or test inventory mismatch")
    return [t for t in targets if t.tests]


def inventory(work):
    rows = json.loads((work / "inventory.json").read_bytes())
    artifacts = json.loads((work / "binaries.json").read_bytes())
    cases, rejected = checked_cases(rows, artifacts)
    for row in rows:
        path = Path(row["file"])
        if path.parts[:3] != ("crates", row["package"], "src") or ".." in path.parts or path.suffix != ".rs":
            raise ValueError("Invalid package source")
    return cases, rejected, checked_targets(work, artifacts, rows)


def detectors(paths):
    """Use only previously named Mutastic failures. Never reuse their outcomes."""
    names = defaultdict(set)
    for path in paths:
        for source, file in json.loads(path.read_bytes())["files"].items():
            for record in file["mutants"]:
                if record.get("status") != "Killed":
                    continue
                line = record["location"]["start"]["line"]
                witnesses = set(record.get("killedBy") or ()) & set(record.get("coveredBy") or ())
                names[source, line].update(witnesses)
    return names


def related(binary, source, hints):
    modules = list(Path(source).with_suffix("").parts[3:])
    if modules[-1] in ("lib", "mod", "main"):
        modules.pop()
    prefix = "::".join(modules) + "::"
    direct = {test for test in binary.tests if test.startswith(prefix)}
    known = {test for test in binary.tests if test in hints or f"{binary.name}::{test}" in hints}
    return direct, known


def owns_bin_source(binary, source):
    if binary.kind != "bin":
        return False
    parts = Path(source).with_suffix("").parts[3:]
    if parts[0] == "bin" and len(parts) > 1:
        return parts[1] == binary.name
    return parts == ("main",) or parts == (binary.name,)


def select(row, targets, hints):
    source = row["file"]
    names = hints.get((source, row["span"]["start"]["line"]), set())
    ranking = []
    for binary in targets:
        if binary.package != row["package"]:
            continue
        direct, known = related(binary, source, names)
        unit = binary.kind in {"bin", "lib", "rlib", "proc-macro", "cdylib", "staticlib"}
        named_bin = owns_bin_source(binary, source)
        score = (not unit, not named_bin, not known, not direct, binary.kind == "bin", binary.key)
        ranking.append((score, binary, direct | known))
    _, target, tests = min(ranking)
    prefixes = {
        "prpl-backend-c11": ("emit_val::tests::runtime::", "emit_val::unboxed::", "test_bundle::"),
        "prpl-backend-llvm": ("ir_emit::tests::",),
    }
    # Keep this first pass scoped to the backend under test. Some LLVM unit
    # tests invoke Zig. Do not equate this narrower inventory with qualification.
    first = {name for name in target.tests if name.startswith(prefixes.get(target.package, ()))}
    return target, first or tests or set(target.tests)


def check_selection(cases, targets, packages, ids):
    if len(set(ids)) != len(ids):
        raise ValueError("Repeated ID")
    if not set(ids) <= cases.keys() or not set(packages) <= {t.package for t in targets}:
        raise ValueError("Unknown ID or package")


def schedule(cases, rejected, targets, hints, packages, ids):
    check_selection(cases, targets, packages, ids)
    plan, skipped = {}, []
    for number, row in cases.items():
        if (packages and row["package"] not in packages) or (ids and number not in ids):
            continue
        if number in rejected:
            skipped.append(dict(id=number, name=row["name"], error=rejected[number]))
            continue
        binary, names = select(row, targets, hints)
        selected, numbers = plan.setdefault(binary, (set(), []))
        selected.update(names)
        numbers.append(number)
    if not (plan or skipped) or (ids and len(ids) != len(skipped) + sum(len(p[1]) for p in plan.values())):
        raise ValueError("Empty or inconsistent selection")
    return plan, skipped


def previous_tests(group, binary):
    """Bind the existing names and controls to the exact executable used before."""
    names = group.get("previous_tests", []) + group["tests"]
    if not group["tests"] or len(set(names)) != len(names) or not set(names) <= set(binary.tests):
        raise ValueError("Invalid previous tests")
    if digest(binary.path) != group["sha256"]:
        raise ValueError("Changed retry executable")
    return set(names)


def retry_candidates(previous, cases, rejected):
    seen = set()
    retry = {}
    for kind in ("detected", "rejected", "missed", "invalid", "exhausted"):
        for result in previous.get(kind, []):
            number = result["id"]
            if type(number) is not int or number in seen or number not in cases:
                raise ValueError("Duplicate or unknown previous case")
            seen.add(number)
            if cases[number]["name"] != result["name"] or (number in rejected) != (kind == "rejected"):
                raise ValueError("Previous mutation identity mismatch")
            if kind in {"missed", "invalid"}:
                retry[number] = result["target"]
    return retry


def retry_targets(previous, cases, rejected, targets, packages, ids):
    if previous.get("diagnostic_only") is not True:
        raise ValueError("Expected a previous diagnostic replay")
    check_selection(cases, targets, packages, ids)
    eligible = retry_candidates(previous, cases, rejected)
    binaries = {"/".join(t.key): t for t in targets}
    chosen = defaultdict(list)
    for number, label in sorted(eligible.items()):
        target = binaries.get(label)
        if target is None or target.package != cases[number]["package"]:
            raise ValueError("Previous target mismatch")
        if (packages and target.package not in packages) or (ids and number not in ids):
            continue
        chosen[target].append(number)
    selected = {n for numbers in chosen.values() for n in numbers}
    if not selected or (ids and selected != set(ids)):
        raise ValueError("Select only previously missed or invalid IDs")
    return chosen


def retry_plan(raw, cases, rejected, targets, packages, ids, tests):
    """Only add observations. Previous failures never become new detections."""
    previous = json.loads(raw)
    chosen = retry_targets(previous, cases, rejected, targets, packages, ids)
    groups = {g["target"]: g for g in previous["groups"]}
    if len(groups) != len(previous["groups"]) or len(set(tests)) != len(tests):
        raise ValueError("Repeated retry group or test")
    plan, history, exhausted = {}, {}, []
    for binary, numbers in chosen.items():
        label = "/".join(binary.key)
        if label not in groups:
            raise ValueError("Missing previous controls")
        used = previous_tests(groups[label], binary)
        new = set(binary.tests) - used
        if tests and not set(tests) <= new:
            raise ValueError("Retry tests must be new names on the same target")
        if new:
            plan[binary] = (set(tests) or new, numbers)
            history[binary] = sorted(used)
        else:
            exhausted.extend(dict(id=n, name=cases[n]["name"], target=label) for n in numbers)
    return plan, history, exhausted


HEADER = re.compile(r"running (\d+) tests?")
CASE = re.compile(r"test ([\w:]+)(?: - should panic)? \.\.\. (ok|FAILED)")
SUMMARY = re.compile(
    r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; 0 ignored; 0 measured; "
    r"(\d+) filtered out; finished in \d+(?:\.\d+)?s"
)


def named_failures(lines, tests):
    n = len(tests)
    if not n or len(lines) < n + 2 or not (header := HEADER.fullmatch(lines[0])) or int(header[1]) != n:
        raise ValueError("Missing test header or wrong count")
    ledger = [CASE.fullmatch(line) for line in lines[1:n + 1]]
    if any(not match for match in ledger) or sorted(m[1] for m in ledger) != sorted(tests):
        raise ValueError("Wrong, ignored, duplicate or missing test")
    return sorted(m[1] for m in ledger if m[2] == "FAILED")


def parse_output(output, tests, filtered):
    """Require both the complete per-name ledger and libtest's matching summary."""
    lines = output.stdout.decode().strip().splitlines()
    n = len(tests)
    failures = named_failures(lines, tests)
    status = "FAILED" if failures else "ok"
    expected = (status, str(n - len(failures)), str(len(failures)), str(filtered))
    summary = SUMMARY.fullmatch(lines[-1])
    if not summary or summary.groups() != expected or output.returncode != (101 if failures else 0):
        raise ValueError(f"Malformed summary or process exit {output.returncode}")
    details = "\n".join(lines[n + 1:-1]).strip()
    if failures:
        heading, sep, listing = details.rpartition("failures:\n")
        if not sep or not heading.startswith("failures:") or sorted(listing.split()) != failures:
            raise ValueError("Missing or mismatched named failure list")
    elif details:
        raise ValueError("Unexpected test output")
    return failures


def execute(command, cwd, env, timeout):
    with subprocess.Popen(command, cwd=cwd, env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, start_new_session=True) as proc:
        try:
            stdout, stderr = proc.communicate(timeout=timeout)
        except subprocess.TimeoutExpired as error:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.communicate()
            raise ValueError("Test process timed out") from error
        return subprocess.CompletedProcess(command, proc.returncode, stdout, stderr)


def witness(path, case):
    if path.is_symlink():
        raise ValueError("Invalid activation file")
    if not path.exists():
        return False
    if case is None or path.read_bytes() != f"{case}\n".encode():
        raise ValueError("Wrong case activation")
    return True


def run_once(work, binary, tests, timeout, case=None):
    command = [binary.path, "--format=pretty", "--color=never", "--test-threads=1", "--exact", *tests]
    with tempfile.TemporaryDirectory(dir=work, prefix="case-") as directory:
        marker = Path(directory) / "activation"
        env = build_env(work, 1)
        env.update(PRPL_RUST_ACTIVATION=str(marker), TMPDIR=directory)
        for key in ("RUST_TEST_NOCAPTURE", "RUST_TEST_SHUFFLE", "RUST_TEST_THREADS", "RUST_TEST_TIME_UNIT"):
            env.pop(key, None)
        if case is not None:
            env["PRPL_RUST_CASE"] = str(case)
        proc = execute(command, work / "source" / "crates" / binary.package, env, timeout)
        try:
            failed = parse_output(proc, tests, len(binary.tests) - len(tests))
            activated = witness(marker, case)
            if failed and not activated:
                raise ValueError("Named failure without activation")
            return failed, activated
        except ValueError as error:
            detail = (proc.stdout[-400:] + proc.stderr[-400:]).decode(errors="replace").strip()
            raise ValueError(f"{error}: {detail}") from error


def attempt(work, binary, tests, timeout, case):
    started = time.monotonic()
    try:
        failed, active = run_once(work, binary, tests, timeout, case)
        result = dict(activated=active, failures=failed)
    except (OSError, ValueError) as error:
        result = dict(error=str(error))
    return dict(result, seconds=round(time.monotonic() - started, 6))


def group(work, binary, tests, ids, timeout, pool):
    label = "/".join(binary.key)
    before = digest(binary.path)
    print(label, len(ids), "cases", len(tests), "tests", flush=True)
    baseline = attempt(work, binary, tests, timeout, None)
    results = {}
    if "error" not in baseline:
        def run(number):
            return attempt(work, binary, tests, timeout, number)
        results = dict(zip(ids, pool.map(run, ids), strict=True))
    recovery = attempt(work, binary, tests, timeout, None)
    summary = dict(target=label, tests=tests, sha256=before, baseline=baseline, recovery=recovery)
    if "error" in baseline or "error" in recovery or digest(binary.path) != before:
        summary["error"] = "Invalid control or changed executable"
    return summary, results


def categorize(result):
    if "error" in result:
        return "invalid"
    if result["failures"]:
        return "detected"
    return "missed"


def run_plan(work, cases, plan, history, report, jobs, timeout):
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        for binary in sorted(plan, key=lambda item: item.key):
            selected, numbers = plan[binary]
            summary, results = group(work, binary, sorted(selected), numbers, timeout, pool)
            if binary in history:
                summary["previous_tests"] = history[binary]
            report["groups"].append(summary)
            for number in numbers:
                result = results.get(number, {})
                if "error" in summary:
                    result = dict(error=summary["error"], observation=result)
                key = categorize(result)
                report[key].append(dict(result, id=number, name=cases[number]["name"], target=summary["target"]))


def replay(work, *, hints=(), packages=(), ids=(), jobs=1, timeout=60, retry=None, tests=()):
    work = Path(work).resolve(strict=True)
    if not 1 <= jobs <= 3 or not 0 < timeout <= 600:
        raise ValueError("Expected 1–3 jobs and timeout up to 600 seconds")
    if (tests and not retry) or (retry and hints):
        raise ValueError("Use exact --test names only with --retry, and --hint only on the first pass")
    start = time.monotonic()
    cases, rejected, targets = inventory(work)
    report = dict(diagnostic_only=True, groups=[], rejected=[], detected=[], missed=[], invalid=[], exhausted=[])
    history = {}
    if retry:
        raw = Path(retry).read_bytes()
        report["previous_sha256"] = hashlib.sha256(raw).hexdigest()
        plan, history, report["exhausted"] = retry_plan(raw, cases, rejected, targets, packages, ids, tests)
    else:
        plan, report["rejected"] = schedule(cases, rejected, targets, detectors(hints), packages, ids)
    run_plan(work, cases, plan, history, report, jobs, timeout)
    report["seconds"] = round(time.monotonic() - start, 6)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--hint", type=Path, action="append", default=[])
    parser.add_argument("--retry", type=Path, help="Extend a diagnostic run on identical binaries, using only new tests")
    parser.add_argument("--test", action="append", default=[], help="Exact new libtest name for --retry (repeatable)")
    parser.add_argument("--package", action="append", default=[])
    parser.add_argument("--id", type=int, action="append", default=[])
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--timeout", type=int, default=60)
    args = parser.parse_args()
    report = replay(args.work, hints=args.hint, packages=args.package, ids=args.id,
                    jobs=args.jobs, timeout=args.timeout, retry=args.retry, tests=args.test)
    filename = "replay.json" if not args.retry else f"retry-{report['previous_sha256'][:16]}.json"
    destination = args.work / filename
    if args.retry and destination.resolve() == args.retry.resolve():
        raise ValueError("Cannot overwrite the previous run")
    with tempfile.NamedTemporaryFile(mode="w", dir=args.work, delete=False) as out:
        json.dump(report, out, sort_keys=True)
    Path(out.name).replace(destination)
    print(destination, {key: len(report[key]) for key in ("detected", "missed", "rejected", "invalid", "exhausted")})
    return 2 if report["invalid"] else int(any(report[key] for key in ("missed", "rejected", "exhausted")))


if __name__ == "__main__":
    raise SystemExit(main())
