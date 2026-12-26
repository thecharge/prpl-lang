"""Capture collection growth on Linux. Native compilation precedes each timed run."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time

from cases import CASES, SIZES, program

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from verify_compatibility import ALPHA7_CLI, verify_previous_cli

ADDRESS_LIMIT = 2 * 1024**3
BOUNDED = ["prlimit", f"--as={ADDRESS_LIMIT}", "--core=0", "--"]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def run(args, work, timeout=90):
    completed = subprocess.run(args, cwd=work, env=dict(os.environ, PRPL_NO_CACHE="1"),
                               timeout=timeout, capture_output=True, text=True)
    if completed.returncode or completed.stderr:
        raise ValueError(f"{args} returned {completed.returncode}: {completed.stderr}{completed.stdout}")
    return completed.stdout


def sample(cmd, work, size, timeout):
    # The intermediate 'time' executable keeps the parent's high-water mark
    # out of the observed child's rusage. Its Linux %M is in KiB.
    maximum = work / "peak"
    start = time.monotonic_ns()
    measured = ["/usr/bin/time", "-q", "-f", "%M", "-o", maximum]
    lines = run([*measured, *BOUNDED, "timeout", "-k", "2s", f"{timeout}s", *cmd],
                work, timeout+5).splitlines()
    elapsed = time.monotonic_ns() - start
    if len(lines) != 2 or lines[1] != f"{size} {size}":
        raise ValueError(f"collection verification failed for {size}: {lines}")
    initial, used, peak, rss = map(int, lines[0].split())
    return dict(elapsed_ns=elapsed, max_rss_bytes=int(maximum.read_text()) * 1024,
                mem_start=initial, mem_used=used, mem_peak=peak, rss_after_build_bytes=rss,
                checked=lines[1])


def profile(cli, work, engine):
    flags = ["profile", "--level", "2", "--slots", "--json"]
    if engine == "native":
        flags.append("--native")
    report = json.loads(run([*BOUNDED, cli, *flags, "case.prpl"], work))
    if report["mode"] != engine or report.get("exit_code", 0):
        raise ValueError(f"wrong or unsuccessful profiler: {report}")
    fields = ("thread_peak_charged_bytes",) if engine == "native" else (
        "vm_peak_bytes", "vm_allocated_bytes", "collection_capacity_bytes")
    return {key: report[key] for key in ("mode", "slots", "os_rss_peak_bytes", *fields)}


def measure(cli, work, case, size, engine, repeats, baseline):
    source = program(case, size)
    (work / "case.prpl").write_text(source)
    vm = engine == "vm"
    if vm:
        cmd = [cli, "run", "--level", "2", "--vm", "case.prpl"]
    else:
        run([cli, "build", "--level", "2", "case.prpl", "-o", "case"], work)
        cmd = [work / "case"]
    try:
        samples = [sample(cmd, work, size, 60) for _ in range(repeats)]
    except ValueError as exc:
        if not (baseline and case == "set" and ("F008:" in str(exc) or "returned 124:" in str(exc))):
            raise
        # Keep a failed baseline explicit. No failure can become a successful candidate.
        reason = str(exc).replace(str(work), "<work>")
        print(engine, case, size, reason, flush=True)
        return dict(engine=engine, case=case, size=size, source=digest(source.encode()),
                    failed=reason, max_rss_bytes=int((work / "peak").read_text()) * 1024)
    row = dict(engine=engine, case=case, size=size, source=digest(source.encode()), samples=samples)
    if not vm:
        row["executable"] = digest((work / "case").read_bytes())
    if not baseline:
        row["profile"] = profile(cli, work, engine)
    print(engine, case, size, [(round(s["elapsed_ns"]/1e6, 2), s["mem_peak"]) for s in samples], flush=True)
    return row


def identity(cli, work):
    cpu = next(s.split(":", 1)[1].strip() for s in Path("/proc/cpuinfo").read_text().splitlines()
               if s.startswith("model name"))
    return dict(cli=digest(cli.read_bytes()), version=run([cli, "--version"], work).strip(),
                cpu=cpu, machine=platform.machine(), kernel=platform.release(),
                cores=sorted(os.sched_getaffinity(0)), cc=run(["cc", "--version"], work).splitlines()[0],
                python=platform.python_version(), runner=digest(Path(__file__).read_bytes()),
                programs=digest(Path(__file__).with_name("cases.py").read_bytes()))


def capture(args, work):
    cli = args.cli.resolve(strict=True)
    if args.baseline:
        verify_previous_cli(cli, ALPHA7_CLI)
    info = identity(cli, work)
    rows = []
    for case, engine, sizes in workloads(args):
        for size in sizes:
            rows.append(measure(cli, work, case, size, engine, args.repeats, args.baseline))
    if identity(cli, work) != info:
        raise ValueError("toolchain or environment changed during comparison")
    return dict(baseline=args.baseline, address_limit=ADDRESS_LIMIT, host=info, measurements=rows)


def workloads(args):
    if args.scale:
        return [("map", "native", [200000]), ("board", "native", [200000]),
                ("int", "vm", [100000]), ("int", "native", [5000000]),
                ("record", "native", [1000000]), ("text", "native", [1000000])]
    return [(case, engine, SIZES) for case in CASES for engine in ("native", "vm")]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("receipt", type=Path)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--baseline", action="store_true", help="require the pinned alpha.7 binary")
    group.add_argument("--scale", action="store_true", help="run large qualification workloads")
    parser.add_argument("--repeats", type=int, default=3, choices=range(1, 10))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = capture(args, Path(work))
    with args.receipt.open("x") as stream:
        json.dump(result, stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    main()
