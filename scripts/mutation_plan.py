"""Plan release and push mutation scopes in one process. Never trust a previous run."""

from collections import Counter
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from release_scope import scratch_parent, supervise

LIMIT_SECONDS = 20 * 60
SHUTDOWN_SECONDS = 15

ROOT = Path(__file__).resolve().parents[1]
DRIVER = ROOT / "scripts/verify_rust_mutations.sh"
WORKER_POLICY = DRIVER.with_name("mutation_workers.sh")
TEST_POLICY = DRIVER.with_name("mutation_nextest.toml")
BASELINE_POLICY = DRIVER.with_name("mutation_baseline.toml")
SCHEDULER = DRIVER.with_name("mutation_cargo.py")
HISTORY = DRIVER.with_name("mutation_history.py")
PACKAGES = DRIVER.with_name("mutation_packages.py")
NATIVE = DRIVER.with_name("mutation_native.py")
TOOLS = ("cargo", "cargo-mutants", "cargo-nextest", "rustc", "cc", "taskset")


def driver_inputs():
    policies = (DRIVER, WORKER_POLICY, TEST_POLICY, BASELINE_POLICY, SCHEDULER, HISTORY, PACKAGES, NATIVE)
    policies += tuple(Path(__file__).with_name(name + ".py") for name in (
        "mutation_qualification", "cargo_mutation_gate", "mutation_build", "mutation_schemata",
        "mutation_bundle_controls", "mutation_replay", "mutation_bundle_replay",
        "mutation_build_restart", "mutation_cargo_graph", "hypergraph_db", "mutation_cargo_cache", "release_receipts", "mutation_plan",
    ))
    return {path.name: digest(path) for path in policies}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def identity(diff, candidate):
    if git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("The mutation candidate changed")
    tools = {name: digest(Path(shutil.which(name))) for name in TOOLS}
    tools["rustc_version"] = subprocess.check_output(["rustc", "-vV"], text=True)
    inputs = {
        "tree": git("rev-parse", "HEAD^{tree}").decode().strip(),
        "revision": git("rev-parse", "HEAD").decode().strip(),
        "driver": driver_inputs(),
        "compiler": digest(candidate),
        "diff": hashlib.sha256(diff).hexdigest(),
        "tools": tools,
        "environment": sorted(os.environ.items()),
    }
    return hashlib.sha256(json.dumps(inputs, sort_keys=True).encode()).hexdigest()


def check_phases(row):
    phases = [(item["phase"], item["process_status"]) for item in row["phase_results"]]
    required = {
        "CaughtMutant": [("Build", "Success"), ("Test", {"Failure": 100})],
        "Unviable": [("Build", {"Failure": 101})],
    }
    if phases != required.get(row["summary"]):
        raise ValueError("Invalid mutation execution or unresolved mutation")


def execution_log(folder, row):
    log = Path(row["log_path"])
    path = folder / log
    if log.parent != Path("log") or path.is_symlink() or not path.resolve().is_relative_to(folder.resolve()):
        raise ValueError("Invalid mutation log path")
    data = path.read_bytes()
    text = data.decode(errors="replace")
    mutation = row["scenario"]["Mutant"]
    if row["summary"] == "Unviable":
        # Cargo also returns 101 for disk exhaustion and build script failures.
        source = re.escape(mutation["file"])
        if not re.search(rf"^error(?:\[E\d+\])?: .+\n\s*--> {source}:", text, re.M):
            raise ValueError("Missing compiler diagnostic in the mutated source")
    else:
        kind = "(?:FAIL|SIGABRT)" if "has overflowed its stack" in text else "FAIL"
        owner = re.escape(mutation["package"])
        if not re.search(rf"^\s*{kind}\s+\[[^]]+\]\s+\(\s*\d+/\d+\) {owner}(?:::\S+)? \S+", text, re.M):
            raise ValueError("Missing failing test for the mutated package")
    return hashlib.sha256(data).digest()


def checked_report(folder):
    selected = folder / "mutants.json"
    outcomes = folder / "outcomes.json"
    expected = Counter(row["name"] for row in json.loads(selected.read_bytes()))
    report = json.loads(outcomes.read_bytes())
    rows = report["outcomes"]
    if not expected or not report["end_time"] or report["total_mutants"] != expected.total():
        raise ValueError("Incomplete mutation campaign")
    if not rows or rows[0]["scenario"] != "Baseline" or rows[0]["summary"] != "Success":
        raise ValueError("Missing passing baseline")
    completed = Counter()
    logs = hashlib.sha256()
    for row in rows[1:]:
        check_phases(row)
        logs.update(execution_log(folder, row))
        completed[row["scenario"]["Mutant"]["name"]] += 1
    if completed != expected or report["timeout"] or report["missed"]:
        raise ValueError("Mutation results do not match the selected changes")
    return digest(selected), digest(outcomes), logs.hexdigest()


def reusable(folder, hashes):
    if folder is None:
        return False
    try:
        return checked_report(folder) == hashes
    except (OSError, ValueError, TypeError, KeyError, IndexError):
        return False


@contextmanager
def campaign_clock():
    """Cover inventory and validation even if a tool hangs outside the worker group."""
    def expired(_signum, _frame):
        raise TimeoutError("Rust mutation campaign exceeded its time budget")

    previous = signal.signal(signal.SIGALRM, expired)
    started = time.monotonic()
    signal.setitimer(signal.ITIMER_REAL, LIMIT_SECONDS)
    try:
        yield started
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous)


def elapsed(started):
    seconds = time.monotonic() - started
    if not 0 < seconds <= LIMIT_SECONDS:
        raise TimeoutError("Rust mutation campaign exceeded its time budget")
    return seconds


def run_scope(diff, output, started=None, groups=None):
    started = time.monotonic() if started is None else started
    deadline = started + LIMIT_SECONDS - SHUTDOWN_SECONDS
    if time.monotonic() >= deadline:
        raise TimeoutError("No mutation worker time remaining")
    # Keep compiler caches in the same private scratch area as the worker inputs.
    # Only the campaign reports belong under target/qualification.
    with tempfile.TemporaryDirectory(dir=scratch_parent(), prefix="prpl-mutation.") as temp:
        (Path(temp) / "changes.diff").write_bytes(diff)
        command = ["bash", DRIVER, temp, output]
        if groups:
            (Path(temp) / "groups.json").write_text(json.dumps(groups))
            command = [sys.executable, "-B", PACKAGES, temp, output]
        status = supervise(command, None, deadline, cwd=ROOT, operation="Rust mutation")
        if status:
            raise subprocess.CalledProcessError(status, command)
    elapsed(started)


def verify(scopes, candidate, directory, started=None):
    started = time.monotonic() if started is None else started
    successful = {}
    events = []
    for name, diff in scopes:
        start = time.monotonic()
        if not re.search(rb"^\+\+\+ b/crates/.*/src/.*\.rs$", diff, re.M):
            print(f"{name}: no changed Rust implementation files", flush=True)
            continue
        key = identity(diff, candidate)
        folder, hashes = successful.get(key, (None, None))
        if reusable(folder, hashes):
            action = "reused"
        else:
            action = "executed"
            output = directory / name
            print(f"{name}: running Rust mutations for {key}", flush=True)
            run_scope(diff, output, started)
            folder = output / "mutants.out"
            hashes = checked_report(folder)
            successful[key] = (folder, hashes)
        if identity(diff, candidate) != key:
            raise ValueError("Mutation inputs changed during validation")
        events.append(dict(scope=name, action=action, identity=key, reports=hashes,
                           seconds=time.monotonic() - start))
        print(f"{name}: {action} verified mutation results for {key}", flush=True)
    elapsed(started)
    return events


def push_bundle(diff, candidate, directory, started):
    import cargo_mutation_gate as gate
    import mutation_qualification as qualification
    if not re.search(rb"^\+\+\+ b/crates/.*/src/.*\.rs$", diff, re.M):
        return []
    key = identity(diff, candidate)
    rows = qualification.candidates(diff)
    output = directory / "push"
    output.mkdir()
    if not rows:
        raise ValueError("Missing push mutation inventory")
    selected, reports = gate.qualify(rows, output, started, 4)
    if selected != Counter(row["name"] for row in rows) or key != identity(diff, candidate):
        raise ValueError("Push inputs or mutation inventory changed")
    return [dict(scope="push", action="executed", identity=key, reports=reports,
                 mode=gate.MODE, seconds=elapsed(started))]


def main(started):
    candidate, output, mode = sys.argv[1:]
    if mode != "push":
        raise ValueError("Only standalone pushes execute inline Rust mutations")
    base = git("merge-base", "origin/main", "HEAD").decode().strip()
    diff = git("diff", "--no-renames", "--no-ext-diff", base, "HEAD", "--", "crates")
    directory = Path(output)
    directory.mkdir(mode=0o700)
    events = push_bundle(diff, Path(candidate), directory, started)
    (directory / "verified.json").write_text(json.dumps(events, indent=2) + "\n")


if __name__ == "__main__":
    with campaign_clock() as start:
        main(start)
