"""Collect a single native replay per panel after independent validation."""
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
DEST = Path(__file__).resolve().parent
HOURS = "2c2e237bd528a0742cb9c474ec7aa329ae6a8730a6232daa3cccd3e439ca9831"
SOURCES = ("examples/taxi_demand/main.prpl", "examples/finance_ledger/taxi/main.prpl",
           "examples/finance_ledger/taxi/partitions.json", "crates/prpl-interop/examples/yellow_taxi.rs",
           "crates/prpl-interop/examples/yellow_taxi/pages.rs",
           "examples/household_power/main.prpl")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def measure(binary, data, zone, horizon, folder):
    clock = folder / "time"
    cmd = ["/usr/bin/time", "-o", clock, "-f", "%e %M", "prlimit", "--as=67108864", "--",
           binary, data, str(zone), str(horizon), "worst"]
    raw = subprocess.check_output(cmd)
    parts = dict(line.split(" ", 1) for line in raw.decode().splitlines())
    z, h, weekly, ridge, day = parts["mae"].split()
    i, date, time, offset, actual, prev, week, forecast, weights = parts["trace"].split(" ", 8)
    if (int(z), int(h), day) != (zone, horizon, i):
        raise ValueError("inconsistent prediction labels")
    seconds, rss = clock.read_text().split()
    return dict(zone=zone, horizon=horizon, weekly=float(weekly), ridge=float(ridge), worst=int(i),
                local=f"{date} {time} {offset}", actual=int(float(actual)), yesterday=int(float(prev)),
                last_week=int(float(week)), prediction=float(forecast), coefficients=json.loads(weights),
                seconds=float(seconds), peak_kib=int(rss), report=digest(raw), svg=digest(parts["svg"].encode()))


def record(work):
    data = work / "native.hours"
    binary = work / "forecast"
    raw = data.read_bytes()
    if digest(raw) != HOURS:
        raise ValueError("unverified pickup counts")
    with tempfile.TemporaryDirectory() as tmp:
        runs = [measure(binary, data, zone, horizon, Path(tmp))
                for zone in (132, 138, 161) for horizon in (1, 6, 24)]
    report = dict(hours=HOURS, platform=platform.system()+" "+platform.machine(),
                  program=digest(binary.read_bytes()), files={s:digest((ROOT/s).read_bytes()) for s in SOURCES},
                  runs=runs)
    (DEST/"pickups.hours").write_bytes(raw)
    (DEST/"runs.json").write_text(json.dumps(report, indent=2)+"\n")


if __name__ == "__main__":
    record(Path(sys.argv[1]).resolve())
