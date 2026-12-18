"""Check the replay data independently before publishing it or accepting a new run."""

import argparse
import hashlib
import json
import subprocess
from functools import lru_cache
from pathlib import Path
from statistics import median

from run import HERE, OUT, REQUEST, RESPONSE, ROOT, checker_hash, sha, validate


def require(condition, message):
    if not condition:
        raise ValueError(message)


# Immutable release containing the reviewed receipts and their source inventory.
ALPHA3 = "45c5b7c975645dfa77f2193cd72e284662be6f92"


@lru_cache(maxsize=32)
def archived_bytes(relative):
    return subprocess.check_output(["git", "show", f"{ALPHA3}:{relative}"], cwd=ROOT)


def archived_report(path):
    relative = path.resolve().relative_to(ROOT)
    data = archived_bytes(str(relative))
    require(path.read_bytes() == data, "changed archived HTTP report")
    return json.loads(data)


def verify_sources(meta, archived):
    for field, wire in [("request", REQUEST), ("response", RESPONSE)]:
        require(
            meta[field + "_sha256"] == hashlib.sha256(wire.encode()).hexdigest(), field
        )
    sources = meta["sources"]
    required = [
        HERE / "load.go",
        HERE / "reference.go",
        HERE / "run.py",
        ROOT / "Cargo.lock",
        ROOT / "examples/http_ping/main.prpl",
        ROOT / "examples/http_ping/pkg.toml",
        ROOT / "crates/prpl-backend-c11/c_src/http_fixed.c",
        ROOT / "crates/prpl-backend-c11/c_src/std_system.c",
        ROOT / "crates/prpl-backend-c11/src/c_runtime_std/system.rs",
        ROOT / "crates/prpl-backend-c11/src/emit_val/helpers.rs",
        ROOT / "crates/prpl-stdlib/src/catalog.rs",
        ROOT / "crates/prpl-vm/src/builtins_rt/std_calls.rs",
    ]
    expected = {}
    for path in required:
        name = str(path.relative_to(ROOT))
        expected[name] = hashlib.sha256(archived_bytes(name)).hexdigest() if archived else sha(path)
    require(sources == expected, "stale sources")


def verify_binaries(meta, compiler):
    bins = meta["binaries"]
    require(
        set(bins) == {"prpl", "prpl-ping", "reference", "load"}
        and all(len(bytes.fromhex(value)) == 32 for value in bins.values()),
        "binary identities",
    )
    if compiler:
        for key in bins:
            require(sha(compiler if key == "prpl" else OUT / key) == bins[key], key)


def verify_order(runs, soak, engines):
    order = [
        (d, i, engine)
        for d in (1, 32)
        for i in range(1, 11)
        for engine in (engines if i % 2 else engines[::-1])
    ]
    require(
        [(r["depth"], r["pair"], r["engine"]) for r in runs] == order, "paired order"
    )
    require((soak["depth"], soak["engine"]) == (32, engines[0]), "capped server")


def verify_row(row, capped):
    validate(row)
    require(row["seconds"] == (30 if capped else 3), "duration")
    limits = ("999424", "0") if capped else ("max", "max")
    require((row["memory_max"], row["swap_max"]) == limits, "memory controls")
    require(
        not int(row["events"]["oom"])
        and 0 < max(row["current_samples_bytes"]) <= row["cgroup_bytes"]
        and 0 < max(row["rss_samples_kib"]) <= row["rss_kib"],
        "memory samples",
    )
    require(row["rps"] == round(row["verified"] * 1e9 / row["elapsed_ns"]), "rate")
    require(all(n % row["depth"] == 0 for n in row["cumulative"]), "partial batch")


def verify_summary(report, runs, engines):
    for depth in (1, 32):
        for engine in engines:
            group = [r for r in runs if r["depth"] == depth and r["engine"] == engine]
            rates = [r["rps"] for r in group]
            mid = median(rates)
            mad = median(abs(n - mid) for n in rates)
            require(
                report["summary"][f"{engine}/{depth}"]
                == {
                    "median_rps": mid,
                    "mad_pct": 100 * mad / mid,
                    "noise_threshold_pct": max(5, 200 * mad / mid),
                    "min_rps": min(rates),
                    "max_rps": max(rates),
                    "peak_rss_kib": max(r["rss_kib"] for r in group),
                    "peak_cgroup_bytes": max(r["cgroup_bytes"] for r in group),
                },
                "summary",
            )


def verify(report, compiler=None, *, archived=False):
    meta, runs, soak = report["metadata"], report["runs"], report["soak"]
    engines = ["prpl-ping", "reference"]
    verify_sources(meta, archived)
    verify_binaries(meta, compiler)
    verify_order(runs, soak, engines)
    for row in runs:
        verify_row(row, False)
    verify_row(soak, True)
    verify_summary(report, runs, engines)
    ns = [0] + soak["times_ns"]
    count = [0] + soak["cumulative"]
    rates = [
        (count[i] - count[i - 1]) * 1e9 / (ns[i] - ns[i - 1]) for i in range(1, 31)
    ]
    require(min(rates) >= 1e6 and soak["cgroup_bytes"] <= 999424, "target missed")
    return min(rates), median(rates), max(rates)


def compare_repeat(review, repeat):
    """Gate repeat throughput against the reviewed ten-trial baseline at each depth."""
    require(review["metadata"]["binaries"] == repeat["metadata"]["binaries"], "different tools")
    compare_rates(review, repeat)


def compare_rates(review, repeat):
    failures = []
    for depth in (1, 32):
        key = f"prpl-ping/{depth}"
        previous = review["summary"][key]
        current = repeat["summary"][key]
        before = previous["median_rps"]
        loss = 100 * (before - current["median_rps"]) / before
        threshold = previous["noise_threshold_pct"]
        print(f"{key} median throughput loss {loss:.2f}%, threshold {threshold:.2f}%")
        if loss > threshold:
            failures.append(key)
    require(not failures, f"{', '.join(failures)} regression: investigate and rerun the full comparison")


def compare_baseline(candidate):
    """Keep the original threshold even when the new replay has higher variance."""
    path = HERE / "baseline.json"
    require(sha(path) == "8963e1f091e917c6ee042c210470452fee234d3453672211fb258fea40ad81b7",
            "changed HTTP baseline")
    original = json.loads(path.read_text())
    verify(original, archived=True)
    for tool in ("load", "reference"):
        require(original["metadata"]["binaries"][tool] == candidate["metadata"]["binaries"][tool],
                f"changed HTTP {tool}")
    print("Against the original alpha.3 baseline:")
    compare_rates(original, candidate)


def samples(report):
    """Sample identity excludes summaries and pair numbers."""
    for row in [*report["runs"], report["soak"]]:
        yield tuple(row["times_ns"]), tuple(row["cumulative"])


def check_repeat_evidence(review, repeat):
    """Keep the original failure and require fresh measurements on the local machine."""
    failed_path = HERE / "failed-repeat.json"
    require(sha(failed_path) == "5e7931c943af896d72091c5083f589c474e158e13b185dd882249da78dcadc1b",
            "changed regression receipt")
    failed = json.loads(failed_path.read_text())
    verify(failed, archived=True)
    require(repeat["metadata"]["checker_sha256"] == review["metadata"]["checker_sha256"],
            "repeat checked a different compiler source")
    original = json.loads((HERE / "baseline.json").read_text())
    seen = {sample for known in (original, review, failed) for sample in samples(known)}
    for sample in samples(repeat):
        require(sample not in seen, "reused measurements: run fresh trials and a fresh capped test")
        seen.add(sample)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path, nargs="?", default=HERE / "report.json")
    parser.add_argument("--archived-alpha3", action="store_true")
    parser.add_argument("--compiler-source", type=Path)
    parser.add_argument("--prpl", type=Path)
    parser.add_argument("--repeat", type=Path)
    args = parser.parse_args()
    historical = args.archived_alpha3
    require(not historical or not (args.prpl or args.compiler_source), "archived and current inputs cannot be mixed")
    data = archived_report(args.report) if historical else json.loads(args.report.read_text())
    if args.compiler_source:
        require(
            data["metadata"]["checker_sha256"] == checker_hash(args.compiler_source),
            "checker source",
        )
    print("Capped interval min/median/max", verify(data, args.prpl, archived=historical))
    if args.repeat:
        repeat = archived_report(args.repeat) if historical else json.loads(args.repeat.read_text())
        verify(repeat, args.prpl, archived=historical)
        if not historical:
            reviewed = archived_report(HERE / "report.json")
            verify(reviewed, archived=True)
            compare_rates(reviewed, data)
            compare_rates(reviewed, repeat)
            historical_samples = {
                sample
                for name in ("baseline", "report", "failed-repeat", "recovery")
                for sample in samples(archived_report(HERE / f"{name}.json"))
            }
            for current in (data, repeat):
                for sample in samples(current):
                    require(sample not in historical_samples, "reused measurements")
                    historical_samples.add(sample)
        compare_baseline(data)
        compare_baseline(repeat)
        print("Against the reviewed candidate:")
        compare_repeat(data, repeat)
        check_repeat_evidence(data, repeat)
    for obj, key in [
        (data["runs"][0], "pair"),
        (data["soak"], "verified"),
        (data["soak"], "cgroup_bytes"),
        (data["soak"], "swap_max"),
        (data["summary"]["reference/1"], "median_rps"),
    ]:
        original = obj[key]
        obj[key] = 1000001
        try:
            verify(data, archived=historical)
        except ValueError:
            pass
        else:
            raise ValueError(f"unnoticed tamper in {key}")
        finally:
            obj[key] = original
    print(
        "40 trials, 30 s capped run, wire hashes, sources and five negative controls passed"
    )
