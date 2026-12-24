"""Run the generated panel profile on one CPU and retain all five phases."""
from collections import defaultdict
import json
import os
from pathlib import Path
import sys

from paired import C, digest, HERE, measure, require, run

PHASES = ["pack", "multiply", "blocked", "full", "blis"]
SHAPES = [(1, 128, 128), (4, 4, 4), (16, 16, 16), (31, 83, 47),
          (64, 64, 64), (128, 128, 128), (128, 128, 1)]
FLAGS = ["-O3", "-std=c11", "-ffp-contract=off", "-DPRPL_ENABLE_BLIS"]


def parse(lines):
    require(len(lines) == 351 and lines[-1].startswith("peak "), "incomplete panel profile")
    rows = defaultdict(list)
    for line in lines[:-1]:
        n, k, m, trial, step, name, reps, scratch, ns, first = line.split()
        shape = int(n), int(k), int(m)
        require(shape in SHAPES and name in PHASES and int(reps)>0, "unknown panel sample")
        require(int(scratch) == ((int(m)+15)//16)*((int(k)+31)//32)*4096, "bad panel count")
        rows[shape].append((int(trial), int(step), name, int(reps), int(scratch), float(ns), first))
    return dict(peak_kib=int(lines[-1].split()[1]), cells=[cell(shape, rows[shape]) for shape in SHAPES])


def cell(shape, values):
    require(len(values) == 50 and len({(v[3], v[6]) for v in values}) == 1, "changed workload")
    times = {key: [] for key in PHASES}
    orders = []
    for trial in range(10):
        group = values[5*trial:5*trial+5]
        require({v[2] for v in group} == set(PHASES), "missing phase")
        orders.append([v[2] for v in group])
        for step, value in enumerate(group):
            require(value[:2] == (trial, step), "changed run order")
            times[value[2]].append(value[5])
    return dict(shape=shape, prepacked_bytes=values[0][4], order=orders, reps=values[0][3],
                first=values[0][6], ns=times, elapsed={k: measure(v) for k,v in times.items()})


def profile(cli, work, include, library):
    source, binary = work/"main.c", work/"panels"
    recipe = Path("tests/language/modules/array.prpl")
    run(cli, "build", "--level", "2", "--emit-c", recipe, "-o", source)
    run("gcc", *FLAGS, "-isystem", include, "-I", work, HERE/"panels.c", library, "-pthread", "-lm",
        "-o", binary)
    cpu = min(os.sched_getaffinity(0))
    env = dict(os.environ, PRPL_THREADS="1", BLIS_NUM_THREADS="16")
    data = parse(run("taskset", "-c", str(cpu), binary, env=env).splitlines())
    inputs = [recipe, HERE/"panels.c", HERE/"panels.py", HERE/"paired.py",
              C/"std_array_product.c", Path("tests/hooks/matmul_time.c")]
    data.update(gcc=run("gcc", "-dumpfullversion").strip(), cpu=cpu, threads=1, flags=FLAGS,
                model=next(row.split(":", 1)[1].strip() for row in Path("/proc/cpuinfo").read_text().splitlines()
                           if row.startswith("model name")),
                compiler=digest(cli), binary=digest(binary), blis=digest(library), generated=digest(source),
                inputs={str(p): digest(p) for p in inputs})
    return data


if __name__ == "__main__":
    compiler, folder, headers, archive = map(Path, sys.argv[1:])
    report = profile(compiler, folder, headers, archive)
    for row in report["cells"]:
        print(row["shape"], *[key+" %.1f" % row["elapsed"][key]["median"] for key in PHASES])
    with (folder/"panels.json").open("x") as stream:
        json.dump(report, stream, separators=(",", ":"), allow_nan=False)
        stream.write("\n")
