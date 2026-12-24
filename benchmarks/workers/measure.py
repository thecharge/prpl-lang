"""Interleave serial and pool measurements on distinct permitted physical cores."""
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from qualification_identity import identity
from release_receipts import digest

HERE = Path("benchmarks/workers")
ROWS = 524303


def output(*args, **kw):
    return subprocess.check_output(args, timeout=120, text=True, **kw)


def physical():
    selected = {}
    allowed = os.sched_getaffinity(0)
    for line in output("lscpu", "-p=cpu,socket,core", "-y").splitlines():
        if line.startswith("#"):
            continue
        cpu, socket, core = map(int, line.split(","))
        if cpu in allowed:
            selected.setdefault((socket, core), cpu)
    if len(selected) < 8:
        raise ValueError("This comparison needs eight permitted physical cores")
    return list(selected.values())[:8]


def expected():
    # Build the reference from ordered leaves, independent of the C tree recursion.
    pattern = (1e16, 1, -1e16, 2, 1e-10, 3, -1e-10)
    sums = []
    for first in range(0, ROWS, 4096):
        total = 0.0
        for i in range(first, min(ROWS, first + 4096)):
            total += pattern[i % 7]
        sums.append(total)
    while len(sums) > 1:
        sums = [a + b for a, b in zip(sums[::2], sums[1::2])] + (sums[-1:] if len(sums) % 2 else [])
    return sums[0]


def main(compiler, work):
    source, probe = HERE / "squares.prpl", HERE / "reduce.c"
    runtime, binary = work / "runtime.c", work / "compare"
    output(compiler, "build", "--level", "3", "--emit-c", source, "-o", runtime)
    output("cc", "-std=c11", "-O3", "-Wall", "-Wextra", "-Werror", "-Wno-unused-function",
           "-I", work, probe, "-lm", "-pthread", "-o", binary)
    files = (source, probe, HERE / "measure.py")
    report = identity(compiler, {str(path): digest(path) for path in files})
    report["data"]["runtime.c"] = digest(runtime)
    cpus = physical()
    target = expected().hex()
    series = []
    widths = [-1, 1, 2, 4, 8]
    rng = random.Random(36013)
    for repeat in range(10):
        for pair in rng.sample(widths, len(widths)):
            mask = cpus[:max(pair, 1)]
            env = dict(os.environ, PRPL_THREADS=str(max(pair, 1)), PRPL_TRACE_WORKERS="0")
            for width in rng.sample([0, pair], 2):
                result = output("taskset", "-c", ",".join(map(str, mask)), binary,
                                str(width), env=env)
                elapsed, value, peak = result.split()
                if float.fromhex(value).hex() != target or not 0 < float(elapsed) < 120 or int(peak) <= 0:
                    raise ValueError("Invalid sum, time or memory")
                series.append(dict(repeat=repeat, pair=pair, width=width,
                                   seconds=float(elapsed), peak_kib=int(peak)))
    medians = {w: statistics.median(r["seconds"] for r in series if r["width"] == w)
               for w in [0, *widths]}
    report.update(rows=ROWS, repetitions=32, cpus=cpus, result=target, samples=series,
                  seed=36013, million_values_per_second={w: ROWS * 32 / t / 1e6 for w, t in medians.items()})
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        main(Path(sys.argv[1]).resolve(), Path(folder))
