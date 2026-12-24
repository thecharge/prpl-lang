"""Run R21 locally and preserve the inputs, timings, peaks and comparison with alpha.7."""
import argparse
import json
from pathlib import Path
from statistics import median
import tempfile

import capture
from checks import REPEATS, previous, validate


def comparison(older, table):
    for key, values in sorted(table.items()):
        case, engine, size = key
        before = older[key]
        old = None
        if "failed" not in before:
            old = {field: median(row[field] for row in before["samples"])
                   for field in ("elapsed_ns", "max_rss_bytes", "mem_peak")}
        yield dict(case=case, engine=engine, size=size, candidate=values, baseline=old,
                   baseline_failure=before.get("failed"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.set_defaults(baseline=False, scale=False, repeats=REPEATS)
    args = parser.parse_args()
    args.cli = args.cli.resolve(strict=True)
    older = previous()
    root = capture.ROOT / "target/delivery"
    root.mkdir(exist_ok=True, parents=True)
    out = Path(tempfile.mkdtemp(prefix="growth.", dir=root))
    print("R21 receipts", out, flush=True)
    with tempfile.TemporaryDirectory() as work:
        host = capture.identity(args.cli, Path(work))
        data = capture.capture(args, Path(work))
    evidence = out / "measurements.json"
    evidence.write_text(json.dumps(data, indent=2) + "\n")
    table = validate(json.loads(evidence.read_text()), host)
    result = list(comparison(older, table))
    (out / "comparison.json").write_text(json.dumps(result, indent=2) + "\n")
    for row in result:
        metrics = row["candidate"]
        print(row["case"], row["engine"], row["size"],
              "charge", metrics["charged_bytes"], "storage", metrics["storage_bytes"],
              "RSS", metrics["max_rss_bytes"], "ns", metrics["elapsed_ns"])
    print(f"R21 passed {len(result)} points for {host['cli']}")


if __name__ == "__main__":
    main()
