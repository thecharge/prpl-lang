"""Verify collection receipts independently of timing and PRPL's two evaluators."""
import json
from pathlib import Path
import re
from statistics import median

import capture
from cases import CASES, SIZES, program
from verify_compatibility import ALPHA7_CLI, CLI_DIGEST

HERE = Path(__file__).resolve().parent
BASELINE = "b3879b6a45c6d2f08c308a922488e516739eb17e6e6388fc3c685146e3b283ee"
ENGINES = ("vm", "native")
REPEATS = 3
PEAKS = ("max_rss_bytes", "mem_peak", "charged_bytes", "storage_bytes", "profile_rss_bytes")
WORK = {(case, engine, n) for case in CASES for engine in ENGINES for n in SIZES}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def number(d, field, minimum=1):
    value = d.get(field)
    require(type(value) is int and value >= minimum, f"invalid {field}={value!r}")
    return value


def rows(data):
    require(data["address_limit"] == capture.ADDRESS_LIMIT, "wrong address limit")
    result = {}
    for row in data["measurements"]:
        key = row["case"], row["engine"], number(row, "size")
        require(key in WORK and key not in result, f"unexpected or duplicate workload {key}")
        source = program(key[0], key[2]).encode()
        require(row["source"] == capture.digest(source), f"workload changed: {key}")
        result[key] = row
    require(result.keys() == WORK, f"missing workloads: {sorted(WORK - result.keys())}")
    return result


def previous():
    data = (HERE / "alpha7.json").read_bytes()
    require(capture.digest(data) == BASELINE, "changed release evidence")
    old = json.loads(data)
    require(old["baseline"] is True and old["host"]["cli"] == ALPHA7_CLI, "wrong release")
    return rows(old)


def profile_measures(report, engine):
    require(report["mode"] == engine, f"wrong profiling engine for {engine}")
    slots = report["slots"]
    live, peak = number(slots, "live", 0), number(slots, "peak")
    takes, drops = number(slots, "acquired"), number(slots, "released", 0)
    require(takes - drops == live and live <= peak <= takes, "unbalanced slots")
    if engine == "native":
        require(live == 0, "native storage leak")
        charge = number(report, "thread_peak_charged_bytes")
        storage = peak * 16
    else:
        charge = number(report, "vm_peak_bytes")
        require((charge + 15) // 16 == peak, "VM charge and slots differ")
        require(number(report, "vm_allocated_bytes") >= charge, "missing VM allocation")
        storage = number(report, "collection_capacity_bytes")
    return dict(charged_bytes=charge, storage_bytes=storage,
                profile_rss_bytes=number(report, "os_rss_peak_bytes"))


def sample_measures(samples, size):
    require(isinstance(samples, list) and len(samples) == REPEATS, "wrong repeat count")
    for run in samples:
        require(run["checked"] == f"{size} {size}", "incorrect length or value count")
        require(number(run, "mem_used", 0) >= number(run, "mem_start", 0), "negative charge")
    return {f: median(number(run, f) for run in samples)
            for f in ("elapsed_ns", "max_rss_bytes", "mem_peak", "rss_after_build_bytes")}


def summarize(row):
    require("failed" not in row, "unsuccessful measurement")
    engine = row["engine"]
    if engine == "native":
        require(re.fullmatch(r"[a-f0-9]{64}", row["executable"]), "missing built executable")
    else:
        require("executable" not in row, "expected the VM")
    values = sample_measures(row["samples"], row["size"])
    values.update(profile_measures(row["profile"], engine))
    return values


def compare_growth(table):
    for case in CASES:
        for engine in ENGINES:
            for a, b in zip(SIZES, SIZES[1:]):
                left, right = table[case, engine, a], table[case, engine, b]
                for field in PEAKS:
                    x, y = number(left, field), number(right, field)
                    require(2 * y <= 5 * x,
                            f"{case}/{engine} {a}->{b} {field} grew {y/x:.3f}x ({x}->{y})")


def validate(candidate, expected_host):
    require(candidate["baseline"] is False, "cannot qualify a baseline as a candidate")
    host = candidate["host"]
    require(host == expected_host and host["cli"] not in (ALPHA7_CLI, CLI_DIGEST), "wrong candidate or host")
    measurements = rows(candidate)
    table = {}
    for key, row in measurements.items():
        try:
            table[key] = summarize(row)
        except (KeyError, TypeError, ValueError) as exc:
            raise ValueError(f"{key}: {exc}") from exc
    compare_growth(table)
    return table
