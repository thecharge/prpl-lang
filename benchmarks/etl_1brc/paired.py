"""Compare the original and fixed-point station programs on identical inputs."""
import json
from pathlib import Path
import random
import shutil
import sys
from statistics import median

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "benchmarks/regex_cache"))
from etl import EXPECTED, RELEASE, STATIONS, digest, identity, output, trial


def compile_program(work, compiler, name):
    project = work / name
    project.mkdir()
    for filename in ("main.prpl", "pkg.toml", "log.csv"):
        path = Path("examples/etl_1brc") / filename
        if name == "split":
            text = output("git", "show", f"{RELEASE}:{path}")
            text = text.replace("fn selected_logs(raw: text)", "fn selected_logs(raw: Data)")
            (project / filename).write_text(text)
        else:
            shutil.copyfile(path, project / filename)
    app = project / "etl.c"
    output(compiler, "build", "--emit-c", project / "main.prpl", "-o", app)
    source = app.read_text()
    required = ("prpl_cap_submit(&_capw" if name == "split" else 'pv_std_frame("group_fixed",')
    if required not in source or "while (pv_next_window(" not in source:
        raise ValueError(f"Unexpected lowering for {name}")
    output("cc", "-O3", "-std=c11", app, "-lm", "-pthread", "-o", project / "etl")
    return {f"{name}/{path.name}": digest(path) for path in sorted(project.iterdir())}


def main(compiler, stations, work):
    if digest(stations) != STATIONS:
        raise ValueError("Station data changed")
    labels = ["split", "fixed"]
    inputs = {"stations": STATIONS, "driver": digest(Path(__file__)),
              "trial": digest(ROOT / "benchmarks/regex_cache/etl.py")}
    for label in labels:
        inputs.update(compile_program(work, compiler, label))
    if inputs["split/log.csv"] != inputs["fixed/log.csv"]:
        raise ValueError("Different warning logs")
    report = identity(compiler, inputs)
    report.update(rows=10000000, lanes=8, expected=EXPECTED, samples=[], seed=814)
    rng = random.Random(report["seed"])
    for pair in range(10):
        for label in rng.sample(labels, 2):
            row = trial(work / label, stations, "etl", pair)
            row["implementation"] = label
            report["samples"].append(row)
            (work / "paired.json").write_text(json.dumps(report, indent=2) + "\n")
    for label in labels:
        for key in ("seconds", "peak_kib"):
            values = [r[key] for r in report["samples"] if r["implementation"] == label]
            print(label, key, min(values), median(values), max(values))
    for row in report["samples"]:
        if row["implementation"] == "fixed" and (row["seconds"] >= 2 or row["peak_kib"] >= 16384):
            raise ValueError(row)


if __name__ == "__main__":
    main(*(Path(p).resolve() for p in sys.argv[1:]))
