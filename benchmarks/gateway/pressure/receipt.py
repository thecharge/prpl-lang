"""Pack or replay the two Linux runs, preserving every latency and upstream arrival."""
import io
import json
from pathlib import Path
import platform
import subprocess
import sys
import tarfile

from verify import HERE, analyze, digest, load, require, schedule, sources

ARCHIVE = "pressure.tar.xz"
REPORT = "pressure.json"
LABELS = ("4", "8")


def pack(work, cli, folders):
    files = ["rss.csv", "primary.log", "backup.log", *(f"{base}.json" for base, _, _ in schedule())]
    with tarfile.open(work/ARCHIVE, "x:xz", preset=3) as archive:
        for workers, path in zip(LABELS, folders, strict=True):
            for name in files:
                raw = load(path, name)
                header = tarfile.TarInfo(f"{workers}/{name}")
                header.size = len(raw)
                archive.addfile(header, io.BytesIO(raw))
    result = dict(compiler=digest(cli), binary=digest(work/"gateway"), client=digest(work/"pressure"),
                  generated=digest(work/"gateway.c"), samples=digest(work/ARCHIVE), sources=sources(),
                  system=platform.system(), kernel=platform.release(), machine=platform.machine(),
                  cpu=next(row.split(": ",1)[1] for row in Path("/proc/cpuinfo").read_text().splitlines()
                           if row.startswith("model name")),
                  gcc=subprocess.check_output(["gcc", "-dumpfullversion"], text=True).strip(),
                  go=subprocess.check_output(["go", "version"], text=True).strip(),
                  gomaxprocs=4, tracing="off", runs=replay(work/ARCHIVE))
    with (work/REPORT).open("x") as stream:
        json.dump(result, stream, indent=2)
        stream.write("\n")
    return result


def replay(path):
    reports = {}
    with tarfile.open(path, "r|xz") as archive:
        def read(name):
            item = archive.next()
            require(item and item.isfile() and item.name == f"{workers}/{name}", "changed raw inventory")
            require(0 < item.size <= 32*1024*1024, "bad raw file size")
            return archive.extractfile(item).read()
        for workers in LABELS:
            reports[workers] = analyze(read)
        require(archive.next() is None, "extra measurements")
    return reports


def check(work):
    report = json.loads((work/REPORT).read_text())
    require(report["sources"] == sources(), "different gateway sources")
    require(report["samples"] == digest(work/ARCHIVE), "different logs")
    require(report["runs"] == replay(work/ARCHIVE), "different results")
    return report


def targets(report):
    for workers in LABELS:
        run = report["runs"][workers]
        high = [batch for batch in run["healthy"] if batch["clients"] == 100]
        normal = [batch for batch in run["healthy"] if batch["clients"] == 50]
        live = [batch["live_median_kib"] for batch in run["failures"]]
        print(workers, "workers, slowest healthy rate", min(r["rps"] for r in normal),
              "worst healthy p99 ns at 100 clients", max(r["p99_ns"] for r in high),
              "peak KiB", run["peak_kib"], "outage medians", live)
        require(len(normal) == len(high) == 3 and len(live) == 12, "missing trials")
        require(all(r["rps"] >= 50000 for r in normal), "healthy throughput")
        require(all(r["p99_ns"] < 25000000 for r in high), "healthy latency")
        require(run["peak_kib"] < 32768 and len(set(live[-6:])) == 1, "live RSS did not settle")


if __name__ == "__main__":
    if len(sys.argv) == 1:
        targets(check(HERE))
    else:
        root, compiler, four, eight = map(Path, sys.argv[1:])
        targets(pack(root, compiler, [four, eight]))
