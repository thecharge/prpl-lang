"""Reconcile native ring and board operations with a separate bounded queue."""
from collections import deque
import json
from pathlib import Path
import subprocess

from release_receipts import ROOT, digest

BASE = Path("benchmarks/workers")
RUNTIME = Path("crates/prpl-backend-c11/c_src")
INPUTS = [BASE/"recent.prpl", BASE/"storage.c", Path("scripts/storage_capture.py"),
          *(RUNTIME/f"{name}.c" for name in ("arena_slots", "rt_core", "std_data", "board_dispatch",
                                           "board_map", "board_storage", "rt_values"))]
KEYS = [engine + count for count in ("2", "3") for engine in ("tree", "slab", "fixed_slab", "heap")]


def source(key):
    return (ROOT/BASE/"recent.prpl").read_text().replace("ring(2)", f"ring({key[-1]})")


def execute(cli, folder, key, env):
    path = folder/"recent.prpl"
    path.write_text(source(key))
    binary = folder/"recent"
    c = path.with_suffix(".c")
    engine = key[:-1]
    args = ["--level", "2", "--mem-engine", engine]
    subprocess.run([cli, "build", *args, "--emit-c", path, "-o", c], env=env, check=True, timeout=60)
    subprocess.run(["gcc", "-O2", "-std=c11", "-I", folder, ROOT/BASE/"storage.c",
                    "-lm", "-pthread", "-o", binary], check=True, timeout=60)
    process = subprocess.run([binary], text=True, capture_output=True, timeout=30, check=True, env=env)
    reference = args if engine != "heap" else args[:2]
    vm = subprocess.check_output([cli, "run", "--vm", *reference, path], text=True, timeout=60, env=env)
    if process.stdout != vm:
        raise ValueError(f"{key} VM disagreement")
    profile = subprocess.check_output([cli, "profile", "--native", "--slots", "--json", *args, path],
                                      text=True, timeout=60, env=env)
    return dict(code=process.returncode, out=process.stdout, log=process.stderr,
                profile=json.loads(profile)["slots"],
                engine=engine, source=digest(path), generated=digest(c), binary=digest(binary))


def expected(capacity):
    queue = deque([10, 20], maxlen=capacity)
    evicted = queue[0] if len(queue) == capacity else "null"
    queue.append(30)
    items = list(queue)
    first = queue.popleft()
    return f"{evicted}\n{items}\n{first}\n10\ntrue\n0\n"


def storage(key, run):
    cap = int(key[-1])
    if run["engine"] != key[:-1] or run["code"] or run["out"] != expected(cap):
        raise ValueError("wrong engine, ring eviction or board lookup")
    operations, trailer = run["log"].split("\x1e")
    engine, operations = operations.split("\n", 1)
    if engine != run["engine"]:
        raise ValueError("compiled storage backend mismatch")
    slots = json.loads(trailer)["slots"]
    if slots != run["profile"]:
        raise ValueError("native profile differs from observed slots")
    if slots["live"] or not 0 < slots["peak"] <= slots["acquired"] == slots["released"]:
        raise ValueError("unbalanced native arena")
    answer = run["out"].splitlines()
    actions = [
        (6, "push 0 1", "Push 10", "Ring slot 0 holds 10."),
        (7, "push 1 2", "Push 20", "Ring slot 1 holds 20."),
        (8, "put 1 1", "Save 10", "The Board now owns one entry named first."),
        (9, f"push {2%cap} {cap}", "Push 30",
         "Ring slot 0 replaces 10." if cap == 2 else "Ring slot 2 fills. No value leaves."),
        (11, f"pop {3%cap} {cap-1}", "Pop", f"Ring slot {3%cap} releases {answer[2]}."),
        (13, "remove 1 0", "Delete first", "The Board releases its entry."),
    ]
    events = []
    for row, (line, reference, label, detail) in zip(operations.splitlines(), actions, strict=True):
        operation, live = row.rsplit(" ", 1)
        if operation != reference or not 0 < int(live) <= slots["peak"]:
            raise ValueError("wrong storage owner or occupancy")
        events.append((line, label, f"{detail} · {live} live arena units"))
        if line == 9:
            events.append((10, "Read Ring", answer[1]))
        if line == 11:
            events.append((12, "Read first", f"The Board still returns {answer[3]}."))
    events.append((14, "Board size", answer[5]))
    events.append((14, "After exit", f"{slots['peak']} peak arena units · {slots['released']} released · 0 live"))
    return events
