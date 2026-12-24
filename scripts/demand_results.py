"""Bind replayable analysis projects to the measured sources and hourly counts."""
import hashlib
import json
from pathlib import Path
import shutil
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

RECEIPT = "9d43e7ada70028a79f6dd0ded5826de5f086c35837fa7ed1e9df252e3846fe60"
FOLDER = Path("benchmarks/taxi_demand")
PROJECT = {
    FOLDER: ("pickups.hours", "runs.json"),
    Path("examples/taxi_demand"): ("main.prpl", "pkg.toml", "replay.sh", "README.md"),
    Path("examples/finance_ledger/taxi"): ("main.prpl", "pkg.toml", "partitions.json"),
    Path("examples/household_power"): ("main.prpl", "pkg.toml", "index.html", "meter.js"),
}


def checked(path, expected):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(f"Different analysis input or result digest for {path.name}")
    return data


def verified(root):
    report = json.loads(checked(root/FOLDER/"runs.json", RECEIPT))
    for path, digest in report["files"].items():
        checked(root/path, digest)
    checked(root/FOLDER/"pickups.hours", report["hours"])
    return report["runs"]


def copy_results(root, destination):
    verified(root)
    target = destination/FOLDER
    target.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(root/FOLDER/"runs.json", target/"runs.json")
    with ZipFile(target.parent/"measurements.zip", "w") as archive:
        for directory, names in PROJECT.items():
            for name in names:
                path = directory/name
                entry = ZipInfo(path.as_posix())
                entry.create_system = 3
                entry.external_attr = 0o100644 << 16
                archive.writestr(entry, (root/path).read_bytes(), compress_type=ZIP_DEFLATED)


def panel(row):
    a, b, c = row["coefficients"]
    week, ridge = row["weekly"], row["ridge"]
    winner = "Weekly" if week < ridge else "Ridge"
    return f"""<details>
      <summary>
        <span>{row['horizon']} h</span>
        <span class="demand-pair">
          <span><i style="width:{week:.4f}%"></i>Weekly {week:.2f}</span>
          <span><i style="width:{ridge:.4f}%"></i>Ridge {ridge:.2f}</span>
        </span>
        <strong>{winner} wins</strong>
      </summary>
      <p>Largest ridge miss · Day {row['worst']} · {row['local']}.
      Observed <b>{row['actual']}</b> pickups. The forecast was <b>{row['prediction']:.2f}</b>.
      The same hour saw {row['yesterday']} pickups yesterday and {row['last_week']} a week earlier.</p>
      <p>With rounded coefficients, the estimate is
      {a:.4f} + ({b:.4f} × {row['yesterday']} + {c:.4f} × {row['last_week']}) / 100.</p>
      <p>One run took {row['seconds']:.2f} s and peaked at {row['peak_kib']:,} KiB RSS.</p>
    </details>"""


def section(root):
    runs = verified(root)
    groups = []
    for zone in (132, 138, 161):
        rows = "".join(panel(row) for row in runs if row["zone"] == zone)
        groups.append(f"<div><h3>Zone {zone}</h3>{rows}</div>")
    return f"""\
    <section class="bench-panel" id="taxi-demand">
      <span class="lab-hero-eyebrow">Measured demand · alpha.8 local run</span>
      <h2>When does last week beat a forecast?</h2>
      <p>At 05:00 in zones 138 and 161, using last week’s count gave a smaller average error.
      In the other seven comparisons, a model fitted to two weeks of pickups did better.</p>
      <p>Each midnight from 22 December 2024 through 31 January 2025, PRPL predicted three hours of the day.
      Hour 1 starts at midnight. Hour 6 starts at 05:00 and hour 24 at 23:00, New York time.
      Ridge combines the same hour yesterday and last week. It penalizes large coefficients during fitting.</p>
      <p>Compare mean absolute error in pickups across 41 days. Shorter bars mean smaller errors.
      Each scale runs from 0 to 100. Open a comparison to see the largest ridge miss.</p>
      <div class="demand-grid">{''.join(groups)}</div>
      <p>The inputs summarize 7,143,597 rows from the
      <a href="https://www.nyc.gov/site/tlc/about/tlc-trip-record-data.page">NYC TLC yellow taxi files</a>.
      We excluded 56 pickups outside their file month from the hourly counts.
      Each Linux x86-64 run read the counts, fitted 41 models and wrote Parquet, SVG and PNG into a report.
      Timings exclude compilation, original file decoding and hourly aggregation. Each setting ran once.</p>
      <h3>When does the household use most power?</h3>
      <p>The <a href="https://doi.org/10.24432/C58K54">UCI household</a> peaked at 20:51 on its average complete day.
      The compiled reader processed 2,075,259 rows and wrote the minute report in 9.93 seconds.
      Peak RSS was 6,748 KiB. This single run included file input and filtering.</p>
      <p><a href="benchmarks/taxi_demand/runs.json">Scores, timings and input digests</a> ·
      <a href="benchmarks/measurements.zip">Download both projects</a> ·
      <a href="examples/README.html#measurements">Run the analyses</a></p>
    </section>"""
