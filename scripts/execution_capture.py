"""Record documentation experiments from native programs and validate their traces."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from release_receipts import ROOT, digest
import storage_capture

BASE = Path("benchmarks/workers")
REPLAY = BASE/"execution.json"
INPUTS = [BASE/"overlap.prpl", BASE/"repair.prpl", BASE/"observe.h",
          Path("scripts/execution_capture.py"), Path("crates/prpl-backend-c11/c_src/cpu_budget.c"),
          Path("crates/prpl-backend-c11/c_src/cap_pool.c"),
          Path("crates/prpl-backend-c11/c_src/shared_chunks.c"),
          Path("crates/prpl-backend-c11/src/emit_val/stmt/loops.rs"), *storage_capture.INPUTS]
SCENARIOS = {"slice": ["2", "0", "4"], "cap": ["1", "2", "0", "fault", "retry"],
             "memory": storage_capture.KEYS}


def inputs():
    return {str(p): digest(ROOT/p) for p in INPUTS}


def source(topic, key):
    if topic == "memory":
        return storage_capture.source(key)
    if topic == "slice":
        text = (ROOT/BASE/"repair.prpl").read_text()
        return text.replace("let index = 2", f"let index = {key}")
    text = (ROOT/BASE/"overlap.prpl").read_text()
    if key == "fault":
        return text.replace("id != -1", "id != 0")
    return text.replace("cap 2", "cap "+("2" if key == "retry" else key))


def execute(cli, folder, topic, key):
    env = dict(os.environ, PRPL_THREADS="3", PRPL_NO_CACHE="1", PRPL_OTEL_MODE="off")
    if topic == "memory":
        return storage_capture.execute(cli, folder, key, env)
    path = folder/(topic+key+".prpl")
    path.write_text(source(topic, key))
    c = path.with_suffix(".c")
    binary = path.with_suffix("")
    subprocess.run([cli, "build", "--level", "2", "--emit-c", path, "-o", c],
                   env=env, check=True, timeout=60)
    extra = ["-include", ROOT/BASE/"observe.h"] if topic == "cap" else []
    subprocess.run(["gcc", "-O2", "-std=c11", *extra, c, "-lm", "-pthread", "-o", binary],
                   check=True, timeout=60)
    process = subprocess.run([binary], text=True, capture_output=True, timeout=30, env=env)
    vm = subprocess.run([cli, "run", "--level", "2", "--vm", path],
                        text=True, capture_output=True, timeout=60, env=env)
    if vm.returncode != process.returncode or process.stdout != vm.stdout:
        raise ValueError(f"{topic}/{key} VM disagreement: {vm.stderr}")
    if key == "fault" and "F001" not in vm.stderr:
        raise ValueError("VM did not reject input zero")
    return dict(code=process.returncode, out=process.stdout, log=process.stderr,
                source=digest(path), generated=digest(c), binary=digest(binary))


def slices(index, run):
    readings = [10, 20, 300, 40, 50]
    positions = list(range(5))
    result = readings.copy()
    result[index] = 30
    left = f"{positions[:index]} {readings[:index]}"
    right = f"{positions[index+1:]} {readings[index+1:]}"
    expected = f"{left}\n{right}\n{result}\n{readings}\n"
    if run["code"] or run["log"] or run["out"] != expected:
        raise ValueError("unexpected slice positions or values")
    return [(5, "Before", left), (7, "After", right), (9, "New list", str(result)),
            (10, "Original", str(readings))]


def parse_event(row, width):
    tag, action, item, count, lane, clock = row.split()
    i, n, worker, stamp = map(int, (item, count, lane, clock))
    if tag != "cap" or n != width or not 0 <= worker < n or i not in range(6):
        raise ValueError("invalid input or lane")
    return action, i, worker, stamp


def transitions(rows, width):
    active, seen, failed, events = {}, set(), [], []
    start = previous = None
    peak = 0
    for row in rows:
        action, i, worker, stamp = parse_event(row, width)
        if previous is not None and stamp < previous:
            raise ValueError("clock ran backwards")
        if action == "start" and worker not in active and i not in seen:
            active[worker] = i
            seen.add(i)
        elif action in ("fault", "finish") and active.pop(worker, None) == i:
            if action == "fault":
                failed.append(i)
        else:
            raise ValueError("unmatched or repeated input")
        peak = max(peak, len(active))
        start = stamp if start is None else start
        previous = stamp
        events.append((7 if action == "fault" else 12, f"{action.capitalize()} {i}",
                       f"Lane {worker} · {len(active)} active · +{(stamp-start)/1000:.1f} µs"))
    if active or not events:
        raise ValueError("missing worker cleanup or empty recording")
    return seen, failed, peak, events


def workers(key, run):
    width = {"1": 1, "0": 3}.get(key, 2)
    rows = run["log"].splitlines()
    if key == "fault":
        if not rows or rows.pop() != "F001: rejected input (line 7)":
            raise ValueError("wrong failure")
    seen, failed, peak, events = transitions(rows, width)
    if key == "fault":
        if failed != [0] or run["code"] != 2 or run["out"] or 2 in seen:
            raise ValueError("expected cancellation without a published result")
        events.append((7, "Stopped", "F001 · No result list was printed."))
        return events
    values = [(sum(range(10000)) + 10000*i) % 65521 for i in range(6)]
    if failed or seen != set(range(6)) or run["code"] or run["out"] != f"{values}\n":
        raise ValueError("incorrect ordered results")
    if peak > width:
        raise ValueError("worker limit exceeded")
    events.append((14, "Printed", run["out"].strip()))
    return events


def validate(topic, key, run):
    text = source(topic, key)
    if sha256(text.encode()).hexdigest() != run["source"]:
        raise ValueError("stale program")
    for field in ("generated", "binary"):
        if len(bytes.fromhex(run[field])) != 32:
            raise ValueError("missing build identity")
    if topic == "memory":
        events = storage_capture.storage(key, run)
    else:
        events = workers(key, run) if topic == "cap" else slices(int(key), run)
    return dict(program=text.splitlines(), events=events, source=run["source"])


def validate_report(report):
    if report["inputs"] != inputs() or report["backend"] != "Linux C11" or report["threads"] != 3:
        raise ValueError("stale capture inputs or backend")
    if set(report["cases"]) != set(SCENARIOS) or len(bytes.fromhex(report["compiler"])) != 32:
        raise ValueError("missing topic or compiler identity")
    for topic, keys in SCENARIOS.items():
        if set(report["cases"][topic]) != set(keys):
            raise ValueError("missing recording")
        for key in keys:
            validate(topic, key, report["cases"][topic][key])


def capture(cli):
    before, compiler = inputs(), digest(cli)
    cases = {}
    with tempfile.TemporaryDirectory() as work:
        for topic, keys in SCENARIOS.items():
            cases[topic] = {}
            for key in keys:
                run = execute(cli, Path(work), topic, key)
                validate(topic, key, run)
                cases[topic][key] = run
    if digest(cli) != compiler:
        raise ValueError("compiler changed during replay")
    report = dict(compiler=compiler, inputs=before, cases=cases, threads=3, backend="Linux C11",
                  gcc=subprocess.check_output(["gcc", "-dumpfullversion"], text=True).strip())
    validate_report(report)
    return report


if __name__ == "__main__":
    report = capture(Path(sys.argv[1]).absolute())
    if len(sys.argv) > 2:
        with Path(sys.argv[2]).open("x") as output:
            json.dump(report, output, indent=2)
            output.write("\n")
    print("Verified three slices, five worker runs and eight memory runs with VM and native output.")
