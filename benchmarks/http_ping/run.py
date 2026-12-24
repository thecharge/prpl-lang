"""Reproduce the two-CPU HTTP comparison in isolated rootless Podman namespaces."""

import argparse
import hashlib
import json
import os
import platform
import shlex
import statistics
import subprocess as sp
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
OUT = ROOT / "target/http-ping"
IMAGE = "ubuntu:24.04"
POD = [
    "podman",
    "run",
    "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"),
    "--pull=never",
    "--read-only",
    "--cap-drop=ALL",
    "--security-opt=no-new-privileges",
    "--user=10001:10001",
    "--pids-limit=64",
]
REQUEST = "GET /ping HTTP/1.1\r\nHost: localhost\r\n\r\n"
RESPONSE = (
    "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nContent-Type: text/plain\r\n\r\npong"
)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def command(*args):
    return sp.check_output(args, cwd=ROOT, text=True, timeout=90).strip()


def checker_hash(root):
    digest = hashlib.sha256()
    for path in sorted((root / "crates/prpl-check/src").rglob("*.rs")):
        digest.update(str(path.relative_to(root)).encode() + b"\0")
        digest.update(bytes.fromhex(sha(path)))
    return digest.hexdigest()


def build(prpl):
    OUT.mkdir(parents=True, exist_ok=True)
    sp.run(
        [
            prpl,
            "build",
            "--level",
            "2",
            "examples/http_ping/main.prpl",
            "-o",
            OUT / "prpl-ping",
        ],
        cwd=ROOT,
        check=True,
    )
    for name in ("reference", "load"):
        sp.run(
            [
                "go",
                "build",
                "-trimpath",
                "-ldflags=-s -w",
                "-o",
                OUT / name,
                HERE / f"{name}.go",
            ],
            env={**os.environ, "CGO_ENABLED": "0"},
            check=True,
        )


def sample(proc, group):
    status = {
        line.split(":")[0]: line.split()[1]
        for line in (proc / "status").read_text().splitlines()
        if line.startswith(("VmHWM:", "Threads:"))
    }
    rss = next(
        line.split()[1]
        for line in (proc / "smaps_rollup").read_text().splitlines()
        if line.startswith("Rss:")
    )
    return [
        int(rss),
        int(status["VmHWM"]),
        int((group / "memory.current").read_text()),
        int((group / "memory.peak").read_text()),
        int(status["Threads"]),
    ]


def collect_samples(args, proc, group, seconds):
    samples = []
    with sp.Popen(args, stdout=sp.PIPE, text=True) as load:
        start = time.monotonic()
        while load.poll() is None:
            if time.monotonic() - start > seconds + 20:
                load.kill()
                raise TimeoutError("load timeout")
            samples.append(sample(proc, group))
            time.sleep(0.05)
        if load.returncode:
            raise RuntimeError("wire oracle or load client failed")
        row = json.load(load.stdout)
    return row, samples


def trial(name, depth, seconds, limited=False):
    limits = ["--memory=999424", "--memory-swap=999424"] if limited else []
    server = command(
        *POD,
        *limits,
        "-d",
        "--network=none",
        "--cpuset-cpus=2,4",
        "-e",
        "GOMAXPROCS=2",
        "-v",
        f"{OUT / name}:/server:ro",
        IMAGE,
        "/server",
        "18082",
    )
    client = f"prpl-load-{server[:12]}"
    try:
        proc = Path("/proc") / command(
            "podman", "inspect", "--format", "{{.State.Pid}}", server
        )
        group = (
            Path("/sys/fs/cgroup")
            / (proc / "cgroup").read_text().strip().split("::/")[1]
        )
        if server not in str(group):
            raise RuntimeError("no per-server cgroup")
        if limited and (
            (group / "memory.max").read_text().strip() != "999424"
            or (group / "memory.swap.max").read_text().strip() != "0"
        ):
            raise ValueError("unverified cgroup limits")
        args = [
            *POD,
            "--rm",
            "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"),
            "--name",
            client,
            "--network=container:" + server,
            "--cpuset-cpus=6,8,10,12",
            "-e",
            "GOMAXPROCS=4",
            "-v",
            f"{OUT / 'load'}:/load:ro",
            IMAGE,
            "/load",
            str(depth),
            str(seconds),
        ]
        row, samples = collect_samples(args, proc, group, seconds)
        ticks = [
            sum(map(int, stat.read_text().split()[13:15]))
            for stat in (proc / "task").glob("*/stat")
        ]
        events = dict(
            line.split() for line in (group / "memory.events").read_text().splitlines()
        )
        row.update(
            memory_max=(group / "memory.max").read_text().strip(),
            swap_max=(group / "memory.swap.max").read_text().strip(),
            events=events,
            current_samples_bytes=[s[2] for s in samples[::5]],
            engine=name,
            seconds=seconds,
            worker_ticks=sorted(ticks),
            rss_kib=max(max(s[:2]) for s in samples),
            cgroup_bytes=max(s[3] for s in samples),
            peak_threads=max(s[4] for s in samples),
            rss_samples_kib=[s[0] for s in samples[::5]],
        )
        validate(row)
        row["rps"] = round(row["verified"] * 1e9 / row["elapsed_ns"])
        print(
            name,
            depth,
            seconds,
            row["rps"],
            "req/s",
            row["rss_kib"],
            "KiB",
            row["cgroup_bytes"],
            "B cgroup",
            flush=True,
        )
        return row
    finally:
        remove_trial_containers(client, server)


def remove_trial_containers(client, server):
    """Release the client's network namespace reference before removing its server."""
    for owned in (client, server):
        sp.run(
            ["podman", "rm", "-f", "--time=0", "--ignore", owned],
            check=True,
            stdout=sp.DEVNULL,
        )


def validate_timeline(times, curve, elapsed_ns):
    if (
        len(times) != len(curve)
        or not times
        or times[-1] != elapsed_ns
        or any(t <= s for s, t in zip([0] + times, times))
    ):
        raise ValueError("invalid timeline")


def validate_workers(row):
    if row["engine"] == "prpl-ping" and (
        row["peak_threads"] != 2
        or len(row["worker_ticks"]) != 2
        or min(row["worker_ticks"]) <= 0
    ):
        raise ValueError("expected two active server workers")


def validate(row):
    n = row["verified"]
    curve = row["cumulative"]
    times = row["times_ns"]
    validate_timeline(times, curve, row["elapsed_ns"])
    if (
        row["request"] != REQUEST
        or row["response"] != RESPONSE
        or n <= 0
        or row["connections"] != 4
        or row["depth"] not in (1, 32)
        or n % row["depth"]
        or len(curve) != row["seconds"]
        or curve[-1] != n
        or any(b <= a for a, b in zip([0] + curve, curve))
        or not row["seconds"] <= row["elapsed_ns"] / 1e9 < row["seconds"] + 1
        or int(row["events"]["oom_kill"])
        or min(row["cgroup_bytes"], row["rss_kib"]) <= 0
    ):
        raise ValueError("invalid wire, time, count or memory evidence")
    validate_workers(row)


def summarize(runs):
    summary = {}
    for depth in (1, 32):
        for engine in ("prpl-ping", "reference"):
            rows = [r for r in runs if r["depth"] == depth and r["engine"] == engine]
            rates = [r["rps"] for r in rows]
            mid = statistics.median(rates)
            mad = statistics.median(abs(x - mid) for x in rates)
            summary[f"{engine}/{depth}"] = {
                "median_rps": mid,
                "mad_pct": 100 * mad / mid,
                "noise_threshold_pct": max(5, 200 * mad / mid),
                "min_rps": min(rates),
                "max_rps": max(rates),
                "peak_rss_kib": max(r["rss_kib"] for r in rows),
                "peak_cgroup_bytes": max(r["cgroup_bytes"] for r in rows),
            }
    return summary


def source_identity(prpl, source):
    files = [
        HERE / "load.go",
        HERE / "reference.go",
        HERE / "run.py",
        ROOT / "examples/http_ping/main.prpl",
        ROOT / "examples/http_ping/pkg.toml",
        ROOT / "crates/prpl-backend-c11/c_src/http_authority.c",
        ROOT / "crates/prpl-backend-c11/c_src/http_fixed.c",
        ROOT / "crates/prpl-backend-c11/c_src/std_system.c",
        ROOT / "crates/prpl-backend-c11/src/c_runtime_std/system.rs",
        ROOT / "crates/prpl-backend-c11/src/emit_val/helpers.rs",
        ROOT / "crates/prpl-stdlib/src/catalog.rs",
        ROOT / "crates/prpl-vm/src/builtins_rt/std_calls.rs",
        ROOT / "Cargo.lock",
    ]
    return {
        "compiler": sha(prpl),
        "checker_sha256": checker_hash(source),
        "sources": {str(p.relative_to(ROOT)): sha(p) for p in files},
    }


def require_same_inputs(before, after):
    if before != after:
        raise ValueError("HTTP benchmark inputs changed during measurement")


def metadata(prpl, source, identity):
    meta = {
        "base": command("git", "rev-parse", "HEAD"),
        "kernel": platform.release(),
        "cpu": command("lscpu", "-J"),
        "rust": command("rustc", "--version"),
        "go": command("go", "version"),
        "zig": command("zig", "version"),
        "prpl": command(prpl, "--version"),
        "image": command("podman", "image", "inspect", "--format", "{{.Id}}", IMAGE),
        "binaries": {
            ("prpl" if p == prpl else p.name): sha(p)
            for p in (prpl, OUT / "prpl-ping", OUT / "reference", OUT / "load")
        },
        "checker_sha256": identity["checker_sha256"],
        "sources": identity["sources"],
        "command": shlex.join(
            [
                "python3",
                "benchmarks/http_ping/run.py",
                "--compiler-source",
                str(source.relative_to(ROOT))
                if source.is_relative_to(ROOT)
                else "./compiler",
                "--prpl",
                str(prpl.relative_to(ROOT)) if prpl.is_relative_to(ROOT) else "./prpl",
            ]
        ),
        "server_cpus": [2, 4],
        "load_cpus": [6, 8, 10, 12],
        "warmup_seconds": 1,
        "request_sha256": hashlib.sha256(REQUEST.encode()).hexdigest(),
        "response_sha256": hashlib.sha256(RESPONSE.encode()).hexdigest(),
    }
    meta["cpu"] = next(
        r["data"]
        for r in json.loads(meta["cpu"])["lscpu"]
        if r["field"] == "Model name:"
    )
    return meta


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler-source", type=Path, default=ROOT)
    parser.add_argument("--prpl", type=Path, required=True)
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    prpl = args.prpl.resolve()
    source = args.compiler_source.resolve()
    identity = source_identity(prpl, source)
    build(prpl)
    meta = metadata(prpl, source, identity)
    require_same_inputs(identity, source_identity(prpl, source))
    runs = []
    for depth in (1, 32):
        for i in range(1 if args.smoke else 10):
            order = ["prpl-ping", "reference"]
            for engine in order[:: (-1 if i % 2 else 1)]:
                runs.append(
                    dict(trial(engine, depth, 1 if args.smoke else 3), pair=i + 1)
                )
    soak = trial("prpl-ping", 32, 3 if args.smoke else 30, limited=True)
    require_same_inputs(identity, source_identity(prpl, source))
    require_same_inputs(meta, metadata(prpl, source, identity))
    if args.smoke:
        return
    summary = summarize(runs)
    report = {"metadata": meta, "runs": runs, "summary": summary, "soak": soak}
    (OUT / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    sp.run(
        [
            sys.executable,
            "-B",
            HERE / "verify_report.py",
            OUT / "report.json",
            "--prpl",
            prpl,
            "--compiler-source",
            source,
        ],
        check=True,
    )


if __name__ == "__main__":
    main()
