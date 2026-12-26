"""Measure matched orders on Linux x86-64 with AVX2. All generated files are temporary."""
import argparse
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import tempfile

from instrument import DIGESTS, digest, oracle, read_lab, same_rows, time_generated

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from verify_compatibility import ALPHA7_CLI, verify_previous_cli

FLAGS = ["-O2", "-mavx2", "-ffunction-sections", "-fdata-sections", "-Wl,--gc-sections"]
SAMPLES = 7
STAGES = [str(n) for n in range(1, 7)] + ["prpl"]


def run(cmd, work):
    result = subprocess.run(cmd, cwd=work, text=True, capture_output=True, timeout=90,
                            env=dict(os.environ, PRPL_NO_CACHE="1", LC_ALL="C"))
    if result.returncode or result.stderr:
        raise ValueError(f"{cmd} exited {result.returncode}: {result.stderr[:1200]}")
    return result.stdout


def compile_c(source, name, work):
    path = work / (name + ".c")
    path.write_text(source)
    run(["gcc", *FLAGS, path, "-o", work / name, "-lm", "-pthread"], work)
    return digest(source.encode())


def build_prpl(cli, files, work, query, expected, options):
    path = work / f"orders_{query}.prpl"
    path.write_text(files[path.name])
    cmd = [cli, "build", "--level", "2", *options, path]
    run(cmd + ["-o", work / "original"], work)
    if run([work / "original"], work) != f"{expected}\n":
        raise ValueError(f"unmodified {query} program gave the wrong sum")
    emitted = run(cmd + ["--emit-c"], work)
    return compile_c(time_generated(emitted, query), query, work)


def measure(work, stage, query, expected):
    peak = work / "rss"
    cmd = [work / query] if stage == "prpl" else [work / "matched", stage, "1000000", query]
    parts = run(["/usr/bin/time", "-f", "%M", "-o", peak, *cmd], work).split()
    if stage != "prpl" and parts[:3] != ["stage", stage, query]:
        raise ValueError(parts)
    total = int(parts[-1] if stage == "prpl" else parts[4])
    if total != expected:
        raise ValueError(f"stage {stage} {query} sum {total} != {expected}")
    times = {key: float(parts[parts.index(key) + 1]) for key in ("build_ms", "query_ms")}
    return dict(times, sum=total, rss_bytes=int(peak.read_text()) * 1024)


def series(work, truth):
    runs = {q: {stage: [] for stage in STAGES} for q in truth}
    for iteration in range(SAMPLES):
        for query in sorted(truth, reverse=bool(iteration % 2)):
            for stage in STAGES[iteration:] + STAGES[:iteration]:
                runs[query][stage].append(measure(work, stage, query, truth[query]["sum"]))
    return runs


def report(args, work):
    files = read_lab(args.lab)
    cli = args.cli.resolve(strict=True)
    if args.baseline:
        verify_previous_cli(cli, ALPHA7_CLI)
    cli_sha = digest(cli.read_bytes())
    truth = oracle()
    sources = {"matched": compile_c(same_rows(files["prpl_lab.c"]), "matched", work)}
    options = ["--optimize"] if args.optimize else []
    for query in truth:
        sources[query] = build_prpl(cli, files, work, query, truth[query]["sum"], options)
    samples = series(work, truth)
    if digest(cli.read_bytes()) != cli_sha:
        raise ValueError("the compiler changed during the measurement")
    return dict(host=platform.machine(), cpu=cpu_name(), affinity=sorted(os.sched_getaffinity(0)),
                gcc=run(["gcc", "-dumpfullversion"], work).strip(), flags=FLAGS, options=options,
                inputs=DIGESTS, generated=sources, cli=cli_sha, oracle=truth, samples=samples)


def cpu_name():
    return next(line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
                if line.startswith("model name"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lab", type=Path)
    parser.add_argument("cli", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--optimize", action="store_true")
    args = parser.parse_args()
    if "avx2" not in Path("/proc/cpuinfo").read_text().split():
        parser.error("this exact prototype requires AVX2")
    with tempfile.TemporaryDirectory() as work:
        result = report(args, Path(work))
    with args.output.open("x") as output:
        json.dump(result, output, indent=2, allow_nan=False)
        output.write("\n")
    for query, stages in result["samples"].items():
        for stage, samples in stages.items():
            ms = statistics.median(sample["query_ms"] for sample in samples)
            print(query, stage, "rows", result["oracle"][query]["rows"], "median ms", ms)


if __name__ == "__main__":
    main()
