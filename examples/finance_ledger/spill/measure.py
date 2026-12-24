"""Run ten randomized pairs against a single immutable reversed ledger on local Linux."""
import csv
from hashlib import sha256
from pathlib import Path
import random
import subprocess
import sys
import tempfile
from time import perf_counter_ns

HERE = Path(__file__).resolve().parent
RAW = "2a56089576d686d99db9f417816d845b7eb25a852a9c3566234078656042b74e"
ORDER = "ae1540971d68a0b8dfc927110f0988e8645c6bdc251129a604d3c48d9c314003"
CLOSING = "869e7f1c7e1a3a663627346848e71514a7b1ed6e0a345187bcc7f49e5d2fa781"


def verify(path, expected):
    if sha256(path.read_bytes()).hexdigest() != expected:
        raise ValueError(f"{path.name} digest mismatch")


def run(root, worker, cap):
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        folder = Path(tmp)
        out = folder/"result"
        command = ["/usr/bin/time", "-o", folder/"resources", "-f", "%U %S %M %I %O",
                   "taskset", "-c", "4", "prlimit", "--as=67108864", "--", "bash", HERE/"merge.sh",
                   worker, root/"unordered", str(cap), "1000000", root/"closing", out]
        start = perf_counter_ns()
        result = subprocess.run(command, capture_output=True, text=True, timeout=90)
        elapsed = perf_counter_ns()-start
        resources = (folder/"resources").read_text().splitlines()[-1].split()
        if result.returncode:
            raise RuntimeError([cap, elapsed, resources, result.stderr])
        label, ns = result.stdout.split()
        verify(out/"ordered", ORDER)
        verify(root/"closing", CLOSING)
        runs = list(out.glob("run-*"))
        sizes = [path.stat().st_size for path in runs]
        if label != "arithmetic_ns" or not 0 < int(ns) < elapsed:
            raise ValueError("invalid posting time")
        if len(runs)*cap != 1_000_000 or sum(sizes) != (out/"ordered").stat().st_size:
            raise ValueError("unexpected external partition count or size")
        return [cap, len(runs), sum(sizes)*2, ns, elapsed, *resources, CLOSING]


def pairs(worker, root):
    order = [0, 1]*5
    random.Random(4129).shuffle(order)
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow("pair,first,rows_per_run,runs,temporary_bytes,arithmetic_ns,elapsed_ns,user_s,system_s,max_rss_kib,in_blocks,out_blocks,closing".split(","))
    for pair, bit in enumerate(order, 1):
        for i, size in enumerate(((25000,125000),(125000,25000))[bit]):
            verify(root/"unordered", RAW)
            verify(root/"closing", CLOSING)
            writer.writerow([pair, int(i==0), *run(root, worker, size)])
            sys.stdout.flush()


if __name__ == "__main__":
    pairs(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
