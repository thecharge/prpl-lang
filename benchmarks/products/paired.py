"""Compare implementations per layout, preserving order and individual timings."""
import hashlib
import json
import math
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tempfile

HERE = Path("benchmarks/products")
FIXTURE = Path("tests/language/array_products.prpl")
C = Path("crates/prpl-backend-c11/c_src")
AUTO = Path("tests/hooks/product_auto.c")
SIZES = (32, 33, 64, 65, 128, 129, 1536, 1537, 4096, 4097, 65536, 65537)
LAYOUTS = [(size, offset) for size in SIZES for offset in (0, 1)]
FLAGS = ["-O3", "-fno-inline", "-fno-ipa-cp", "-fno-tree-vectorize"]


def require(ok, message):
    if not ok:
        raise ValueError(message)


def measure(values):
    require(len(values) == 10 and all(math.isfinite(x) and x > 0 for x in values), "invalid samples")
    return dict(median=median(values), minimum=min(values), maximum=max(values))


def compare(times, name):
    stats = {k: measure(v) for k, v in times.items()}
    best = min((k for k in times if k != name), key=lambda k: stats[k]["median"])
    ratios = sorted(a/b for a, b in zip(times[best], times[name], strict=True))
    require(all(math.isfinite(x) and x > 0 for x in ratios), "invalid ratio")
    return dict(baseline=best, speedup=median(ratios), lower=ratios[1],
                passed=median(ratios) >= 1.10 and ratios[1] > 1.0)


def parse_cell(lines, size, offset, names):
    times, order, results = {k: [] for k in sorted(names)}, [], set()
    for trial in range(10):
        row = []
        for slot in range(len(names)):
            n, pos, number, idx, name, reps, value, ns = next(lines).split()
            require((int(n), int(pos), int(number), int(idx)) == (size, offset, trial, slot),
                    "wrong pair or position")
            require(int(reps) == 8000000//size and name in names and name not in row,
                    "bad repetition count or kernel")
            results.add(int(value))
            times[name].append(float(ns))
            row.append(name)
        order.append(row)
    require(len(results) == 1 and len({tuple(row) for row in order}) > 1, "wrong value or fixed order")
    return dict(length=size, offsets=[offset, 3*offset], value=results.pop(), order=order, ns=times,
                elapsed={k: measure(v) for k, v in times.items()},
                comparisons={k: compare(times, k) for k in times})


def parse(text):
    rows = text.splitlines()
    require(len(rows) > 1 and rows[-1].startswith("peak "), "missing memory observation")
    peak = int(rows[-1].split()[1])
    names = {row.split()[4] for row in rows[:-1]}
    require(names >= {"scalar", "compiler", "dispatch"} and
            names <= {"scalar", "compiler", "dispatch", "avx2", "avx512", "vnni"}, "unexpected set")
    require(peak > 0 and len(rows) == 1 + len(LAYOUTS)*10*len(names), "incomplete measurements")
    lines = iter(rows[:-1])
    cells = [parse_cell(lines, size, offset, names) for size, offset in LAYOUTS]
    return dict(cells=cells, peak_kib=peak)


def eligible(cells, name, selected):
    require(selected and len(set(selected)) == len(selected), "empty or duplicate selection")
    by_key = {(c["length"], c["offsets"][0]): c for c in cells}
    require(len(by_key) == len(cells) and set(by_key) == set(LAYOUTS), "incomplete layouts")
    checks = []
    for key in selected:
        cell = by_key[key]
        require(cell["offsets"] == [key[1], 3*key[1]] and name in cell["ns"], "unsupported layout")
        checks.append(compare(cell["ns"], name)["passed"])
    return all(checks)


def run(*args, **kwargs):
    return subprocess.check_output(args, timeout=180, text=True, **kwargs)


def inspect_loop(assembly, function, instruction, tool):
    body = assembly.split("\npv_signed_"+function+":\n", 1)[1].split(".size", 1)[0]
    loops = re.findall(r"(?ms)^(\.L\d+):\n((?:(?!^\.L\d+:).)*?^\s*j\w+\s+\1$)", body)
    label, loop = next(pair for pair in loops if instruction in pair[1])
    source = label + ":\n" + loop + "\n"
    report = run(tool, "-mcpu=znver4", "-iterations=100", "-bottleneck-analysis", input=source)
    return dict(assembly=source, analysis=report.split("Instruction Info:")[0].strip())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def profile(cli, work, tool):
    cpu = min(os.sched_getaffinity(0))
    source, obj, binary = work/"main.c", work/"auto.o", work/"profile"
    run(cli, "build", "--level", "2", "--emit-c", FIXTURE, "-o", source)
    run("gcc", "-O3", "-march=native", "-c", AUTO, "-o", obj)
    build = ["gcc", *FLAGS, "-I", work, HERE/"paired.c"]
    run(*build, obj, "-pthread", "-lm", "-o", binary)
    report = parse(run("taskset", "-c", str(cpu), binary))
    model = next(row.split(":", 1)[1].strip() for row in Path("/proc/cpuinfo").read_text().splitlines()
                 if row.startswith("model name"))
    inputs = [FIXTURE, AUTO, Path("tests/hooks/product_host.c"), C/"packed_product.c",
              HERE/"paired.c", HERE/"paired.py"]
    report.update(cpu=cpu, threads=1, model=model, compiler=digest(cli), binary=digest(binary),
                  gcc=run("gcc", "-dumpfullversion").strip(), flags=FLAGS, generated=digest(source),
                  inputs={str(path): digest(path) for path in inputs})
    if tool:
        asm = run(*build, "-S", "-o", "-")
        report["model_tool"] = run(tool, "--version").splitlines()[0]
        report["loops"] = {name: inspect_loop(asm, name, op, tool) for name, op in
                           (("wide", "vpmaddwd"), ("avx2", "vpmaddwd"), ("vnni", "vpdpbusd"))}
    return report


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as root:
        data = profile(Path(sys.argv[1]).resolve(), Path(root), sys.argv[3] if len(sys.argv)>3 else None)
    if len(sys.argv) > 2:
        with Path(sys.argv[2]).open("x") as stream:
            json.dump(data, stream, separators=(",", ":"), allow_nan=False)
            stream.write("\n")
    for kernel in data["cells"][0]["ns"]:
        print(kernel, "all layouts eligible", eligible(data["cells"], kernel, LAYOUTS))
    require(not eligible(data["cells"], "scalar", LAYOUTS), "deliberately slower baseline accepted")
