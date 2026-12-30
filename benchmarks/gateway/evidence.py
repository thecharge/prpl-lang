"""Recompute the original outage and the expanded API independently from saved samples."""
from collections import defaultdict
from hashlib import sha256
import json
from math import ceil, isclose
from pathlib import Path
import sys
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

from compare_reports import HERE, ROOT, digest, inputs, require
from mixed import BODY, CLIENTS, KINDS, ROUNDS, specs

LOGS = ["gateway.json", "healthy.json", "phases.json", "issued.jsonl", "results.jsonl",
        "admissions.jsonl", "upstreams.jsonl", "mixed.json"]


def sources():
    files = [HERE/name for name in ("run.sh", "mixed.py", "measure.mjs", "traffic.mjs", "upstream.mjs", "evidence.py")]
    files += [ROOT/"examples/gateway/lookup"/name for name in ("main.prpl", "pkg.toml")]
    return inputs() | {str(p.relative_to(ROOT)): digest(p) for p in files}


def decode(parts):
    return {name.split(".")[0]: (json.loads(data) if name.endswith(".json")
            else [json.loads(line) for line in data.splitlines()]) for name, data in parts.items()}


def percentile(rows, unit=1):
    values = sorted((r["end"]-r["start"])/unit for r in rows)
    require(values and values[0] > 0, "missing or invalid durations")
    return [values[ceil(p*len(values)/100)-1] for p in (50, 95, 99, 100)]


def phase(row, marks):
    if row["end"] < marks["stop"]:
        return "before"
    if row["start"] < marks["down"]:
        return "loss"
    if row["end"] <= marks["restarting"]:
        return "outage"
    if row["start"] < marks["ready"]:
        return "restart"
    return "recovery"


def check_distribution(summary, samples):
    values = percentile(samples)
    require(summary["count"] == len(samples) and summary["failures"] == 0, "phase counts")
    for key, observed in zip(("p50", "p95", "p99", "worst"), values, strict=True):
        require(abs(summary[key]-observed) <= .00050001, key)


def indexed(rows, first, count):
    by_path = {row["path"]: row for row in rows}
    require(len(by_path) == len(rows) == count, "missing or duplicate request")
    require(set(by_path) == {f"/items/{i}" for i in range(first, first+count)}, "changed request ID")
    return by_path


def check_outage(data):
    report, marks = data["gateway"], data["phases"]
    issued = indexed(data["issued"], 0, 10000)
    results = indexed(data["results"], 0, 10000)
    routes = indexed(data["admissions"], 0, 10000)
    arrivals, groups = defaultdict(list), defaultdict(list)
    for row in data["upstreams"]:
        require(not row["privateHeaders"], "private headers")
        arrivals[row["path"]].append(row["label"])
    for path, row in results.items():
        name = row["upstream"]
        require(row["start"] == issued[path]["start"] and row["status"] == 200, path)
        require(name in ("primary", "backup") and json.loads(row["body"]) == dict(path=path, upstream=name), path)
        attempts = 1 if name == "primary" else 2
        require(routes[path] == dict(path=path, upstream=name, id=path[7:], attempts=attempts), "admission")
        require(arrivals[path] in ([[name]] if attempts == 1 else [[name], ["primary", "backup"]]), path)
        groups[phase(row, marks)].append(row)
    require(arrivals["/items/2000"] == ["primary", "backup"], "outage trigger")
    require(all(row["upstream"] == "backup" for row in groups["outage"]), "offline primary")
    require(all(row["upstream"] == "primary" for row in groups["recovery"]), "primary recovery")
    require(marks["stop"] <= marks["down"] < marks["restarting"] < marks["ready"], "phase timing")
    for key in ("before", "loss", "outage", "restart", "recovery"):
        check_distribution(report["latencyMs"][key], groups[key])
    duration = marks["restarting"]-marks["down"]
    count = len(groups["outage"])
    require(count == report["outageSuccesses"] and duration == report["outageMs"], "outage")
    require(isclose(report["failoverLoadRps"], count*1000/duration), "outage rate")
    require(report["retries"] == sum(row["attempts"]-1 for row in routes.values()), "retry count")
    require(report["repeatedArrivals"] == sum(len(arrivals[path])-1 for path in results), "repeated arrivals")
    require(report["missing"] == report["droppedDuringFailover"] == 0, "loss")


def check_original(data):
    report, healthy = data["gateway"], data["healthy"]
    require(report["concurrency"] == 50 and report["tracing"] == "off", "original workload")
    require(report["requests"] == 5000 and report["outageWorkload"] == 10000, "request counts")
    indexed(healthy["times"], 10000, 5000)
    require(all(row["status"] == 200 for row in healthy["times"]), "health status")
    require(isclose(report["rps"], 5000/healthy["seconds"]), "healthy rate")
    check_distribution(report["healthyLatencyMs"], healthy["times"])
    check_outage(data)


def check_events(page, seen):
    entries = page.removesuffix("\n\n").split("\n\n")
    sequence = []
    for item in entries:
        event_id, name, payload = item.splitlines()
        require(name == "event: selected" and event_id.startswith("id: "), "event type")
        value = json.loads(payload.removeprefix("data: "))
        number = value.pop("sequence")
        require(value == dict(status=200, upstream="primary", attempts=1), "selection")
        require(seen.setdefault(number, event_id) == event_id, "changed event ID")
        sequence.append(number)
    require(sequence == list(range(max(1, sequence[-1]-31), sequence[-1]+1)), "event window")


def check_row(row, journal, seen):
    kind, index, value = row["kind"], row["index"], row["value"]
    expected = specs(index)[KINDS.index(kind)][0]
    require(row["path"] == expected, "mixed route")
    require(row["status"] == (201 if kind == "transfer" else 200), "mixed status")
    media = {"events": "text/event-stream", "report": "application/octet-stream"}
    require(row["media"] == media.get(kind, "application/json"), "mixed media")
    if kind == "report":
        require(value == sha256(BODY).hexdigest(), "binary data")
    elif kind == "events":
        check_events(value, seen)
    elif kind == "transfer":
        key = f"order-{index}"
        require(value == journal[f"key-{key}.json"], "posting")
        require(value == dict(key=key, id=value["id"], source=17, destination=22,
                              debit=-100-index, credit=100+index), "debit and credit")
    else:
        path, _, query = expected.partition("?")
        require(value == dict(path=path, query=query), "lookup")
        backup = kind == "weighted" and index%10 >= 7
        require(row["upstream"] == ("backup" if backup else "primary"), "routing")


def check_mixed(report):
    count = CLIENTS*ROUNDS
    require(report["clients"] == CLIENTS and report["rounds"] == ROUNDS, "mixed load")
    require(not report["tls"] and not report["tracing"] and report["workers"] == 4, "mixed options")
    require(len(report["journal"]) == len({row["id"] for row in report["journal"].values()}) == count, "keys")
    by_kind, seen = defaultdict(list), {}
    for row in report["rows"]:
        check_row(row, report["journal"], seen)
        by_kind[row["kind"]].append(row)
    require(len(set(seen.values())) == count and set(seen) == set(range(1, count+1)), "event coverage")
    for kind in KINDS:
        require(sorted(r["index"] for r in by_kind[kind]) == list(range(count)), "missing mixed call")
    duration = max(r["end"] for r in report["rows"])-min(r["start"] for r in report["rows"])
    return dict(rate=len(report["rows"])*1e9/duration,
                latency={kind: percentile(by_kind[kind], 1e6) for kind in KINDS})


def verify(parts):
    files = decode(parts)
    from compare_reports import _plaintext_inputs
    require(_plaintext_inputs(files["identity"]["sources"]) == _plaintext_inputs(sources()), "source identity")
    require(files["identity"]["binary"] == files["mixed"]["binary"], "gateway binary")
    check_original(files)
    return files["gateway"], files["mixed"], check_mixed(files["mixed"])


def write(work, compiler):
    identity = dict(sources=sources(), compiler=digest(compiler), binary=digest(work/"gateway"))
    parts = {name: (work/name).read_bytes() for name in LOGS}
    parts["identity.json"] = json.dumps(identity, sort_keys=True).encode()
    _, _, stats = verify(parts)
    print("Mixed service requests/s", round(stats["rate"], 2))
    with ZipFile(work/"samples.zip", "x") as archive:
        for name, data in parts.items():
            entry = ZipInfo(name)
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, data, compress_type=ZIP_DEFLATED)


if __name__ == "__main__":
    write(Path(sys.argv[1]), Path(sys.argv[2]))
