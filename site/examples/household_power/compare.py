"""Replay the same verified file with the portable and experimental AVX2 FFT stages."""

import hashlib
from pathlib import Path
import random
import statistics
import subprocess
import sys
import tempfile

from verify import CONTENT, CREDIT


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def build(cli, work):
    source = Path(__file__).with_name("main.prpl").resolve()
    subprocess.run([cli, "build", "--level", "3", "--emit-c", source, "-o", "main.c"], cwd=work, check=True)
    print("C", sha(work / "main.c"))
    for name in ("portable", "wide"):
        flags = ["-DPRPL_FFT_COMPARE_AVX2"] if name == "wide" else []
        subprocess.run(["gcc", "-O3", "-ffp-contract=off", "-fno-tree-vectorize", "-fno-inline",
                        *flags, "main.c", "-o", name, "-lm", "-pthread"], cwd=work, check=True)
        print(name, sha(work / name))
    body = subprocess.check_output(["objdump", "-d", "--disassemble=pv_fft_stage_avx2", "wide"], cwd=work)
    if b"vaddsubpd" not in body or "avx2" not in Path("/proc/cpuinfo").read_text().split():
        raise SystemExit("This comparison needs AVX2 on x86-64 Linux.")


def run(work, raw):
    order = [0, 1] * 5
    random.Random(42017).shuffle(order)
    reference = None
    samples = {"portable": [], "wide": []}
    for pair, bit in enumerate(order, 1):
        for name in (("portable", "wide"), ("wide", "portable"))[bit]:
            result = subprocess.run(["/usr/bin/time", "-f", "%e %M", work / name, raw.name, "4093", "0", "15"],
                                    cwd=raw.parent, capture_output=True, timeout=180)
            print(pair, name, result.returncode, result.stderr.decode().strip(), flush=True)
            result.check_returncode()
            digest = hashlib.sha256(result.stdout).hexdigest()
            if reference is None:
                reference = digest
                print("summary", digest)
            if digest != reference or not result.stdout.startswith(b"rows 2075259 25979 2049280 1358\n"):
                raise ValueError(f"output mismatch {digest}")
            seconds, kib = result.stderr.split()
            samples[name].append((float(seconds), int(kib)))
    for name, pairs in samples.items():
        durations, rss = zip(*pairs)
        print(name, "min", min(durations), "median", statistics.median(durations), "max/p95",
              max(durations), "peak KiB", max(rss))


if __name__ == "__main__":
    compiler, source_file = [Path(p).resolve() for p in sys.argv[1:]]
    if sha(source_file) != CONTENT:
        raise ValueError("unexpected household input")
    print(CREDIT)
    with tempfile.TemporaryDirectory() as root:
        build(compiler, Path(root))
        run(Path(root), source_file)
