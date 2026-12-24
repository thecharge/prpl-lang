"""Time the repository's 128 MiB log queries after checking every result."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import time

NORMAL = b"2026-12-12T10:00:00Z INFO service=checkout latency_ms=12 status=200 msg=order_ok\n"
ERROR = b"2026-12-12T10:00:01Z ERROR service=payments timeout=950ms code=GATEWAY_TIMEOUT\n"
WARN = b"2026-12-12T10:00:02Z WARN service=ledger retry=3 timeout=420ms msg=retrying\n"
BLOCK = NORMAL * 98 + ERROR + WARN
REPEATS = 128 * 1024**2 // len(BLOCK)
QUERIES = {
    "rare": (["-F", "GATEWAY_TIMEOUT"], REPEATS),
    "case": (["-i", "gateway_timeout"], REPEATS),
    "common": (["error warn"], 0),
    "alternative": (["(ERROR|WARN).*timeout=[0-9]+"], 2 * REPEATS),
}


def digest(path):
    with open(path, "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def corpus(path):
    if not path.exists():
        with path.open("xb") as stream:
            for _ in range(REPEATS):
                stream.write(BLOCK)
    with path.open("rb") as stream:
        for i in range(REPEATS):
            if stream.read(len(BLOCK)) != BLOCK:
                raise ValueError(f"Corpus differs at block {i}")
        if stream.read(1):
            raise ValueError("Unexpected trailing bytes")


def run(binary, data, args, count):
    start = time.perf_counter_ns()
    proc = subprocess.run([binary, "-c", *args, data], capture_output=True, timeout=60, check=False)
    ms = (time.perf_counter_ns() - start) / 1e6
    want = (0, f"{count}\n".encode(), b"") if count else (1, b"", b"")
    if (proc.returncode, proc.stdout, proc.stderr) != want:
        raise ValueError(f"{binary} {args} expected {want!r}, got {proc}")
    return ms


def measure(binaries, data, rounds):
    result = {}
    for name, (args, count) in QUERIES.items():
        times = {key: [] for key in binaries}
        keys = list(binaries)
        for i in range(rounds + 1):
            for key in keys:
                elapsed = run(binaries[key], data, args, count)
                if i:
                    times[key].append(elapsed)
            keys = keys[1:] + keys[:1]
        medians = {k: statistics.median(v) for k, v in times.items()}
        result[name] = dict(args=args, expected=count, median_ms=medians, samples_ms=times)
        print(name, medians, flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--rounds", default=7, type=int)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("Choose at least one measured round.")
    corpus(args.data)
    binaries = {"candidate": args.binary.resolve(), "rg": Path(shutil.which("rg"))}
    if args.baseline:
        binaries["baseline"] = args.baseline.resolve()
    identity = {key: dict(sha256=digest(path), size=path.stat().st_size)
                for key, path in binaries.items()}
    result = dict(platform=platform.platform(), affinity=sorted(os.sched_getaffinity(0)),
                  binaries=identity, data_sha256=digest(args.data), size=args.data.stat().st_size,
                  queries=measure(binaries, args.data, args.rounds))
    with args.output.open("x") as stream:
        json.dump(result, stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    main()
