"""Observe four credential-free ACP peers through an independent PTY on Linux."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import math
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import termios
import time

FIXTURE = Path(__file__).resolve().parents[2] / "examples/agent_workspace/fixture.py"
CLOCK = time.monotonic
TICKS = os.sysconf("SC_CLK_TCK")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_until(master, pattern, seconds=4):
    limit = CLOCK() + seconds
    text = b""
    while CLOCK() < limit and select.select([master], [], [], max(0, limit - CLOCK()))[0]:
        text = text[-8192:] + os.read(master, 65536)
        if pattern in text:
            return
    raise TimeoutError((pattern, text[-180:]))


def drain(master, deadline):
    count = 0
    while CLOCK() < deadline and select.select([master], [], [], max(0, deadline - CLOCK()))[0]:
        count += len(os.read(master, 65536))
    return count


@contextmanager
def peers(client, width, sampling, fixture=FIXTURE, count=4):
    with tempfile.TemporaryDirectory() as work:
        paths = [Path(work, f"peer-{n}") for n in range(count)]
        for path in paths:
            path.mkdir()
        peer = [sys.executable, "-B", fixture]
        args = [client, *([] if sampling else ["--no-sample"]), "--replay", "--", *peer]
        for path in paths[1:]:
            args.extend([":::", path, *peer])
        master, slave = pty.openpty()
        termios.tcsetwinsize(slave, (24 if width == 80 else 50, width))
        process = subprocess.Popen(args, cwd=paths[0], stdin=slave, stdout=slave, stderr=slave,
                                   start_new_session=True)
        try:
            for n in range(count):
                read_until(master, f"Session fixture-peer-{n}".encode())
                os.write(master, b"\x06")
            read_until(master, f"REPLAY 1 of {count}".encode())
            yield master, process.pid
            os.write(master, b"\x1d")
            read_until(master, b"PRPL workspace exit 130")
            assert process.wait(timeout=5) == 130
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=5)
            os.close(master)
            os.close(slave)


def children(pid):
    return list(map(int, Path(f"/proc/{pid}/task/{pid}/children").read_text().split()))


def counters(pid):
    status = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    rss = int(Path(f"/proc/{pid}/statm").read_text().split()[1]) * os.sysconf("SC_PAGE_SIZE") // 1024
    return {"ticks": int(status[11]) + int(status[12]), "rss_kib": rss, "start": int(status[19])}


def snapshot(owner):
    controllers = children(owner)
    agents = [pid for proc in controllers for pid in children(proc)]
    assert len(controllers) == len(agents) == 4
    return {"host": counters(owner), "controllers": list(map(counters, controllers)),
            "fixtures": list(map(counters, agents))}


def idle(client, width, seconds, sampling):
    with peers(client, width, sampling) as (master, pid):
        drain(master, CLOCK() + 0.6)
        start = counters(pid)
        t0 = CLOCK()
        transferred = drain(master, t0 + seconds)
        elapsed = CLOCK() - t0
        ticks = counters(pid)["ticks"] - start["ticks"]
        return {"sampling": sampling, "duration": elapsed, "bytes": transferred,
                "ticks": ticks, "host_cpu_pct": 100 * ticks / (elapsed * TICKS)}


def run(master, pid, seconds, report):
    times = []
    start = CLOCK()
    report["memory"] = []
    sample_at = start
    next_turn = start
    count = 0
    replacements = 0
    while CLOCK() - start < seconds:
        if CLOCK() >= sample_at:
            report["memory"].append({"seconds": CLOCK() - start, **snapshot(pid)})
            sample_at += 30
            print("churn", count, "turns", report["memory"][-1]["host"], flush=True)
        # Type separately from submitting. Observe the actual echoed prompt through the outer PTY.
        if count % 16 < 4:
            os.write(master, b"/new\n")
            request = 3 + count // 4 + count // 16
            read_until(master, f"Session fresh-{request}".encode())
            replacements += 1
        word = f"measure-{count:08d}".encode()
        before = CLOCK()
        os.write(master, word)
        read_until(master, word)
        times.append((CLOCK() - before) * 1000)
        os.write(master, b"\n")
        read_until(master, b"Receipt " + word)
        count += 1
        os.write(master, b"\x06")
        read_until(master, f"REPLAY {count % 4 + 1} of 4".encode())
        next_turn += 0.25
        drain(master, next_turn)
    report["memory"].append({"seconds": CLOCK() - start, **snapshot(pid)})
    report.update(turns=count, sessions=replacements + 4, elapsed=CLOCK() - start,
                  p99_ms=sorted(times)[math.ceil(len(times)*.99) - 1], echo_ms=times)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("client", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--seconds", type=int, default=1800)
    parser.add_argument("--idle", type=int, default=15)
    parser.add_argument("--width", type=int, choices=[80, 160], default=80)
    args = parser.parse_args()
    client = args.client.resolve()
    files = [client, client.with_name("libworkspace.so"), client.with_name("prpl-chat"),
             client.parent / "vt/lib/libghostty-vt.so.1", FIXTURE, Path(__file__)]
    identity = {p.name: digest(p) for p in files}
    report = {"mode": "fixture replay", "inputs": identity, "width": args.width, "ticks_per_second": TICKS}
    if args.seconds < 1 or args.idle < 1 or args.output.exists():
        parser.error("Use positive durations and a new output file.")
    report["idle"] = [idle(client, args.width, args.idle, setting) for setting in (False, True)]
    with peers(client, args.width, True) as (master, pid):
        run(master, pid, args.seconds, report)
    assert identity == {p.name: digest(p) for p in files}, "benchmark inputs changed"
    with args.output.open("x") as output:
        json.dump(report, output, separators=(",", ":"))
        output.write("\n")
    print("seconds", report["elapsed"], "turns", report["turns"], "p99 ms", report["p99_ms"])


if __name__ == "__main__":
    main()
