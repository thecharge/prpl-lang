"""Reconcile each HTTP exchange with both process journals and live Linux RSS."""
from collections import Counter
import gzip
import json
from itertools import accumulate
from pathlib import Path
from statistics import median
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from compare_reports import digest, inputs, ROOT


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sources():
    files = [HERE/name for name in ("origin.go", "client.go", "main.go", "verify.py", "run.sh", "receipt.py")]
    return inputs() | {str(file.relative_to(ROOT)): digest(file) for file in files}


def schedule():
    for i, clients in enumerate([100, 50, 100, 50, 100, 50, 100]):
        yield 1000000+100000*i, clients, 50000 if i else 10000
    for i in range(12):
        yield i*10000, 50, 10000


def validate_reply(row, uid, arrivals):
    label = row["Upstream"]
    require(label in ("primary", "backup") and row["Status"] == 200 and not row["Error"], "HTTP reply")
    require(row["ID"] == uid and row["RequestID"] == str(uid), "wrong request ID")
    expected = json.dumps(dict(upstream=label, path=f"/items/{uid}"), separators=(",", ":"))
    require(row["Body"] == expected, "wrong upstream body")
    require(row["Attempts"] == ("1" if label == "primary" else "2"), "wrong attempt count")
    visits = tuple(counts.pop(uid, 0) for counts in arrivals)
    require(visits == (1, 0) if label == "primary" else visits in ((0, 1), (1, 1)), "wrong arrivals")
    return visits == (1, 1)


def check_phase(batch, row, groups):
    start, end = row["Start"], row["End"]
    if end < batch["Stop"]:
        phase = "before"
    elif start < batch["Down"]:
        phase = "stopping"
    elif end <= batch["Restart"]:
        phase = "offline"
    elif start < batch["Ready"]:
        phase = "starting"
    else:
        phase = "after"
    if phase in ("before", "after"):
        require(row["Upstream"] == "primary", "primary availability")
    if phase == "offline":
        require(row["Upstream"] == "backup", "offline routing")
    groups[phase].append(end)


def distribution(times):
    ordered = sorted(times)
    return {f"p{q}_ns": ordered[(len(times)*q+99)//100-1] for q in (50, 95, 99, 100)}


def outage(batch, groups):
    trigger = batch["Results"][2000]
    require(trigger["Start"] < batch["Stop"] < trigger["End"] and trigger["Upstream"] == "backup", "held ID")
    require(batch["Stop"] <= batch["Down"] < batch["Restart"] < batch["Ready"] < batch["End"], "outage markers")
    duration = batch["Restart"]-batch["Down"]
    require(groups["before"] and groups["offline"] and groups["after"], "missing outage phase")
    return dict(offline_ns=duration, offline_ok=len(groups["offline"]),
                offline_rps=len(groups["offline"])*1e9/duration,
                recovery_ns=min(groups["after"])-batch["Ready"],
                phases={key: len(rows) for key, rows in groups.items()})


def verify_batch(batch, plan, arrivals, samples):
    base, clients, count = plan
    rows = batch["Results"]
    require((batch["Base"], batch["Clients"], len(rows)) == plan, "batch dimensions")
    begin, end = batch["Begin"], batch["End"]
    times, last = [], [begin]*clients
    groups = {name: [] for name in ("before", "stopping", "offline", "starting", "after")}
    visits = Counter()
    duplicates = backup = 0
    for i, row in enumerate(rows):
        repeated = validate_reply(row, base+i, arrivals)
        duplicates += repeated
        client = row["Client"]
        require(0 <= client < clients and last[client] <= row["Start"] < row["End"] <= end, "client overlap")
        last[client] = row["End"]
        visits[client] += 1
        times.append(row["End"]-row["Start"])
        backup += row["Upstream"] == "backup"
        if base < 1000000:
            check_phase(batch, row, groups)
            if i == 2000:
                require(repeated, "missing held arrival")
    require(len(visits) == clients and set(visits.values()) == {count//clients}, "missing client")
    events = sorted((row[k], step) for row in rows for k, step in (("Start", 1), ("End", -1)))
    peak = max(accumulate(step for _, step in events))
    require(peak == clients, "client concurrency")
    rss = [size for tick, size in samples if begin <= tick <= end]
    require(len(rss) >= 3, "missing live RSS samples")
    report = dict(base=base, clients=clients, peak=peak, calls=count, rps=count*1e9/(end-begin),
                  retries=backup, repeated=duplicates, missing=0, errors=0,
                  live_median_kib=median(rss), live_max_kib=max(rss), **distribution(times))
    if base < 1000000:
        report.update(outage(batch, groups))
    else:
        require(not backup and not duplicates, "unhealthy baseline")
    return report


def analyze(read):
    samples = [tuple(map(int, row.split(b","))) for row in read("rss.csv").splitlines()]
    require(all(t > 0 and size > 0 for t, size in samples) and samples == sorted(samples), "bad RSS")
    logs = [Counter(map(int, read(f"{name}.log").splitlines())) for name in ("primary", "backup")]
    results = []
    end = 0
    for plan in schedule():
        batch = json.loads(read(f"{plan[0]}.json"))
        require(end < batch["Begin"], "overlapping batches")
        end = batch["End"]
        results.append(verify_batch(batch, plan, logs, samples))
    require(not any(logs), "unrequested upstream arrival")
    return dict(warmup=results[0], healthy=results[1:7], failures=results[7:],
                peak_kib=max(size for _, size in samples), rss_samples=len(samples))


def load(folder, name):
    if name.endswith(".json"):
        with gzip.open(folder/(name+".gz")) as stream:
            return stream.read()
    return (folder/name).read_bytes()


if __name__ == "__main__":
    for directory in sys.argv[1:]:
        folder = Path(directory)
        report = analyze(lambda name: load(folder, name))
        with (folder/"verified.json").open("x") as output:
            json.dump(report, output, indent=2)
            output.write("\n")
        print(folder, "all requests reconciled", report["peak_kib"], "KiB")
