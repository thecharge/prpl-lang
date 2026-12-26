"""Render the verified prpl-task vs go-task benchmark dossier into benchmarks.html."""
from __future__ import annotations

from html import escape
from hashlib import sha256
import json
import math
from pathlib import Path
import shutil
from statistics import median

RESULT_PATH = Path("benchmarks/prpl_task/taskfile_bench.json")
EXPECTED = {
    "b1_cold_list": (30, ["check", "default", "lint"]),
    "b2_checksum_50": (15, []),
    "b3_parallel_16": (15, [f"worker{i}" for i in range(16)]),
}


def verified(root, runner=None):
    data = json.loads((root / RESULT_PATH).read_bytes())
    if runner and sha256(runner.read_bytes()).hexdigest() != data["prpl_task"]["sha256"]:
        raise ValueError("The timed task runner differs from the release")
    if data["workloads"].keys() != EXPECTED.keys():
        raise ValueError("Incomplete task comparison")
    for key, (runs, expected) in EXPECTED.items():
        for name in ("prpl_task", "go_task"):
            row = data["workloads"][key][name]
            times = row["samples_ms"]
            if row["expected"] != expected or row["runs"] != runs or len(times) != runs:
                raise ValueError(f"Incorrect outputs or sample count for {key} {name}")
            if any(not math.isfinite(t) or t <= 0 for t in times) or round(median(times), 2) != row["median_ms"]:
                raise ValueError(f"Invalid timings for {key} {name}")
            if row["peak_rss_kib"] <= 0 or round(row["peak_rss_kib"] / 1024, 2) != row["peak_rss_mib"]:
                raise ValueError(f"Invalid memory measurement for {key} {name}")
    return data


def copy_results(root: Path, out: Path) -> None:
    src = root / RESULT_PATH
    if not src.is_file():
        return
    dst = out / RESULT_PATH
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dst)


def _row(label: str, prpl_val: str, go_val: str, delta: str) -> str:
    return (
        f"<tr><th scope='row'>{escape(label)}</th>"
        f"<td><strong>{escape(prpl_val)}</strong></td>"
        f"<td>{escape(go_val)}</td>"
        f"<td>{escape(delta)}</td></tr>"
    )


def section(root: Path) -> str:
    src = root / RESULT_PATH
    if not src.is_file():
        return ""
    data = verified(root)
    p_sz = data["prpl_task"]["stripped_bytes"] / 1024.0
    g_sz = data["go_task"]["bytes"] / (1024.0 * 1024.0)
    sz_ratio = data["go_task"]["bytes"] / data["prpl_task"]["stripped_bytes"]
    wl = data["workloads"]
    rows = [_row("Executable size", f"{p_sz:.0f} KiB", f"{g_sz:.2f} MiB", f"{sz_ratio:.1f}×")]
    for key in ("b1_cold_list", "b2_checksum_50", "b3_parallel_16"):
        w = wl[key]
        p, g = w["prpl_task"], w["go_task"]
        spd = g["median_ms"] / max(p["median_ms"], 0.01)
        ram = g["peak_rss_mib"] / max(p["peak_rss_mib"], 0.01)
        rows.append(_row(
            w["label"],
            f"{p['median_ms']:.2f} ms · {p['peak_rss_mib']:.2f} MiB",
            f"{g['median_ms']:.2f} ms · {g['peak_rss_mib']:.2f} MiB",
            f"{spd:.1f}× time · {ram:.1f}× peak RSS",
        ))
    return f"""<section class="bench-panel" id="taskfile-bench">
      <h3>Pure-PRPL <code>prpl-task</code> vs. Official <code>go-task</code> v3.42.1</h3>
      <p>Both binaries run identical <code>Taskfile.yml</code> v3 files on Linux x86-64. See the <a href="guides/taskfile-runner.html">Taskfile Runner guide</a> or <a href="benchmarks/prpl_task/taskfile_bench.json">raw JSON receipt</a>.</p>
      <div class="table-scroll" tabindex="0">
        <table>
          <thead><tr><th>Workload</th><th>prpl-task (PRPL)</th><th>go-task v3.42.1</th><th>Go / PRPL</th></tr></thead>
          <tbody>{"".join(rows)}</tbody>
        </table>
      </div>
    </section>"""
