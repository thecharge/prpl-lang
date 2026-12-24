"""Check matched orders receipts, including every individual result."""
import argparse
import json
import math
from pathlib import Path
from statistics import median

from capture import FLAGS, SAMPLES, STAGES
from instrument import DIGESTS, oracle


def require(condition, label):
    if not condition:
        raise ValueError(f"invalid orders measurement: {label}")


def check_run(sample, expected):
    require(set(sample) == {"rss_bytes", "sum", "build_ms", "query_ms"}, "fields")
    require(type(sample["sum"]) is int and sample["sum"] == expected, "sum")
    require(type(sample["rss_bytes"]) is int and sample["rss_bytes"] > 0, "RSS")
    for field in ("build_ms", "query_ms"):
        value = sample[field]
        require(type(value) in (float, int) and math.isfinite(value) and value > 0, field)


def check(receipt, truth, qualify):
    require(receipt["inputs"] == DIGESTS and receipt["oracle"] == truth, "inputs")
    require(receipt["flags"] == FLAGS and receipt["host"] == "x86_64", "target")
    require(set(receipt["samples"]) == set(truth), "queries")
    for query, answer in truth.items():
        stages = receipt["samples"][query]
        require(set(stages) == set(STAGES), "stages")
        for runs in stages.values():
            require(len(runs) == SAMPLES, "sample count")
            for sample in runs:
                check_run(sample, answer["sum"])
    full = receipt["samples"]["all"]
    reference = median(item["query_ms"] for item in full["6"])
    compiled = median(item["query_ms"] for item in full["prpl"])
    if qualify:
        require(receipt["options"] == ["--optimize"], "missing optimization")
        require(compiled <= 3 * reference, "full sum exceeds three times stage 6")
    return compiled / reference


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", nargs="+", type=Path)
    parser.add_argument("--qualify", action="store_true")
    args = parser.parse_args()
    truth = oracle()
    for path in args.receipt:
        ratio = check(json.loads(path.read_text()), truth, args.qualify)
        print(f"{path.name} full sum / stage 6 = {ratio:.2f}")


if __name__ == "__main__":
    main()
