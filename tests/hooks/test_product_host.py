"""Replay the Linux x86-64 kernel boundary and retain single-threaded pairs."""
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile

CLI = Path(sys.argv[1]).resolve()
FIXTURE = Path("tests/language/product_lanes.prpl")
C = Path("crates/prpl-backend-c11/c_src/packed_product.c")
AUTO = Path("tests/hooks/product_auto.c")
PROBE = Path("tests/hooks/product_host.c")


def run(*args):
    return subprocess.check_output(args, timeout=180, text=True)


def check_instructions(binary, scalar):
    asm = run("objdump", "-d", binary)
    if scalar:
        if "<pv_signed_avx2>" in asm or "<pv_signed_wide>" in asm:
            raise ValueError("portable build includes specialized dispatcher")
        return
    for name, op in (("avx2", r"vpmaddwd\s+%ymm"), ("wide", r"vpmaddwd\s+%zmm"),
                     ("vnni", r"vpdpbusd\s+[^\n]*%zmm")):
        body = asm.split("<pv_signed_"+name+">:\n", 1)[1].split("\n\n", 1)[0]
        if not re.search(op, body):
            raise ValueError(f"{name} missing {op}")
    baseline = asm.split("<reference>:\n", 1)[1].split("\n\n", 1)[0]
    if "imul" not in baseline or re.search("vpm|vpdp", baseline):
        raise ValueError("reference is not scalar")


def parse(lines):
    header = lines[0].split()
    if header[:5] != ["guarded", "1560", "scalar", "compiler", "dispatch"]:
        raise ValueError("incorrect guard count or missing baseline")
    sizes = [32, 33, 128, 129, 1536, 1537, 4096, 4097, 65536, 65537]
    samples = []
    for line in lines[1:]:
        variant, length, reps, first, left, right = line.split()
        if first not in ["0", "1"] or min(float(left), float(right)) <= 0:
            raise ValueError("invalid paired measurement")
        samples.append(dict(kernel=variant, n=int(length), reps=int(reps), first=int(first),
                            ns=[float(left), float(right)]))
    expected = {(k, n): 10 for k in header[3:] for n in sizes}
    if Counter((s["kernel"], s["n"]) for s in samples) != expected:
        raise ValueError("missing or duplicate samples")
    return dict(cases=1560, variants=header[2:], pairs=samples)


def verify(work):
    cpu = min(os.sched_getaffinity(0))
    pinned = ["taskset", "-c", str(cpu)]
    source, obj = work/"main.c", work/"auto.o"
    run(CLI, "build", "--level", "2", "--emit-c", FIXTURE, "-o", source)
    run("gcc", "-O3", "-march=native", "-c", AUTO, "-o", obj)
    flags = ["gcc", "-O3", "-fno-inline", "-fno-ipa-cp", "-fno-tree-vectorize", "-I"+str(work)]
    for scalar in (True, False):
        binary = work/("portable" if scalar else "dispatched")
        extra = ["-DPRPL_FORCE_SCALAR"] if scalar else []
        run(*flags, *extra, PROBE, obj, "-lm", "-pthread", "-o", binary)
        check_instructions(binary, scalar)
        lines = run(*pinned, binary, *extra).splitlines()
        if scalar and lines != ["guarded 1560 scalar compiler dispatch"]:
            raise ValueError("incorrect forced baseline")
    report = parse(lines)
    report.update(cpu=cpu, threads=1, gcc=run("gcc", "-dumpfullversion").strip(),
                  model=next(s.split(":", 1)[1].strip() for s in Path("/proc/cpuinfo").read_text()
                             .splitlines() if s.startswith("model name")))
    report["inputs"] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in
                        [CLI, FIXTURE, source, C, AUTO, PROBE, Path(__file__)]}
    print(report["model"], lines[0], len(report["pairs"]), "pairs")
    if len(sys.argv) == 3:
        with Path(sys.argv[2]).open("x") as output:
            json.dump(report, output, separators=(",", ":"))
            output.write("\n")


if __name__ == "__main__":
    if platform.machine() != "x86_64" or sys.platform != "linux":
        sys.exit("This qualification requires Linux x86-64.")
    with tempfile.TemporaryDirectory() as folder:
        verify(Path(folder))
