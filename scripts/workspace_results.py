"""Show only the four observed PTY runs for this terminal and workload."""
from hashlib import sha256
import json
import math
from pathlib import Path
import shutil
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

RESULT = Path("benchmarks/agent_workspace/runs.json")
DIGEST = "da6b5c7bd6d5712f03c073e9c120166ee3423c297ddb57b781e948759874a8d6"


def validate(report):
    expected = [(80, 1), (80, 4), (160, 1), (160, 4)]
    if [(r["width"], r["peers"]) for r in report["runs"]] != expected:
        raise ValueError("Missing or repeated terminal run")
    inputs = report["runs"][0]["inputs"]
    for row in report["runs"]:
        if row["inputs"] != inputs or row["mode"] != "fixture replay" or row["events_per_peer"] != 100000:
            raise ValueError("Mismatched terminal inputs")
        points = sorted(row["ms"])
        if len(points) != 160 or points[math.ceil(.99*len(points))-1] != row["p99_ms"]:
            raise ValueError("Incorrect terminal p99")
        if not all(math.isfinite(x) and x >= 0 for x in points):
            raise ValueError("Invalid terminal duration")
        readings = list(zip(row["start_rows"], row["end_rows"], strict=True))
        if len(readings) != row["peers"] or not all(0 < a < b < 100000 for a, b in readings):
            raise ValueError("Inactive terminal peer")


def verified(root):
    data = (root/RESULT).read_bytes()
    if sha256(data).hexdigest() != DIGEST:
        raise ValueError("Unreviewed terminal result digest")
    report = json.loads(data)
    for name, digest in report["files"].items():
        if sha256((root/name).read_bytes()).hexdigest() != digest:
            raise ValueError(f"Different terminal input digest for {name}")
    validate(report)
    return report


def copy_results(root, destination):
    report = verified(root)
    folder = (destination/RESULT).parent
    folder.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(root/RESULT, destination/RESULT)
    with ZipFile(folder/"source.zip", "w") as archive:
        for name in sorted([*report["files"], str(RESULT)]):
            entry = ZipInfo(name)
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, (root/name).read_bytes(), compress_type=ZIP_DEFLATED)


def panel(row):
    points = sorted(row["ms"])
    width, count = row["width"], row["peers"]
    label = "1 peer" if count == 1 else "4 peers"
    size = "80 × 24" if width == 80 else "160 × 50"
    middle = (points[79]+points[80])/2
    tail = row["p99_ms"]
    return f"""<details>
    <summary>{size} · {label}<strong>{tail:.2f} ms p99</strong>
    <span aria-hidden="true"><i style="width:{min(100, 4*tail):.4f}%"></i></span></summary>
    <p>Median {middle:.2f} ms. Slowest key {points[-1]:.2f} ms.</p>
    <p>All {count*row['events_per_peer']:,} tool events arrived. The peer received the final prompt intact.</p>
    </details>"""


def section(root):
    panels = "".join(panel(row) for row in verified(root)["runs"])
    return f"""<section class="bench-panel" id="agent-terminal">
    <span class="lab-hero-eyebrow">Linux x86-64 · local replay</span>
    <h2>Can I keep typing while four agents report progress?</h2>
    <p>Each scripted peer sent 100,000 tool updates. A second terminal typed 160 prompts during the stream.
    It timed each final keystroke until the character appeared in the terminal output.
    The measurement excludes monitor refresh and model inference.</p>
    <p>Each bar shows the 99th percentile on a 25 ms scale. Only one key took longer than this value in each run.
    Open a result to see the median and slowest key.</p>
    <div class="terminal-grid">{panels}</div>
    <p><a href="examples/README.html#agent-workspace">Run the terminal</a> ·
    <a href="benchmarks/agent_workspace/runs.json">Inspect all 640 timings and file digests</a> ·
    <a href="benchmarks/agent_workspace/source.zip">Download the measured source</a></p>
    </section>"""
