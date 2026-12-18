"""Measure release stages and retain their results after temporary builds are removed."""

from pathlib import Path
import argparse
import json
import subprocess
import time


def directory_bytes(paths):
    existing = [str(path) for path in paths if path.is_dir()]
    if not existing:
        return 0
    output = subprocess.check_output(["du", "-s", "-B1", "--", *existing], text=True)
    return sum(int(line.split("\t", 1)[0]) for line in output.splitlines())


def record(path, commit, stage, status, directories):
    now = time.monotonic_ns()
    report = json.loads(path.read_text()) if path.exists() else {"commit": commit, "stages": []}
    if report["commit"] != commit:
        raise ValueError("Cannot combine stage results from different commits")
    rows = report["stages"]
    used = directory_bytes(directories)
    if rows:
        last = rows[-1]
        if "exit" in last:
            raise ValueError("Stage report is already complete")
        last.update(elapsed_ns=now - last["started_ns"], end_bytes=used, exit=status)
    if stage is not None:
        rows.append({"stage": stage, "started_ns": now, "start_bytes": used})
    temporary = path.with_suffix(".tmp")
    temporary.write_text(json.dumps(report, indent=2) + "\n")
    temporary.replace(path)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--stage")
    parser.add_argument("--exit", type=int, default=0)
    parser.add_argument("directories", type=Path, nargs="*")
    args = parser.parse_intermixed_args()
    record(args.receipt, args.commit, args.stage, args.exit, args.directories)
