"""Accessible portal tables from the same measurements as the archived charts."""

from html import escape
import math

TITLES = {
    "w1_ingest": "W1 · 605 MiB NDJSON Ingest",
    "w2_signal": "W2 · Signal pipeline · 2M events",
    "w3_ledger": "W3 · Safety ledger · 1M transfers",
    "w4_concurrent": "W4 · Different KV models · Unranked",
    "w5_edge": "W5 · CLI startup",
    "w6_radix": "W6 · Image radix sort · 1M pixels",
}
PHASES = ("baseline", "optimized")
SOURCE = "https://github.com/thecharge/prpl-lang/tree/main/lang-bench-360"
METHOD = '<section class="report-card">\n      <h2>What Each Workload Tests &amp; Methodology</h2>'
NOTES = (
    "Baseline is the standard build. Optimized uses tuned code or flags for the same task. "
    "Rank uses only optimized time. Each time is the median of 10 runs, or 30 for W5. "
    "The top bar shows baseline speed. The lower bar shows optimized speed. Longer is faster. W4 uses different sharing models, so it has no rank. "
    "Other tests shared the CPU during measurement.",
    "Rank uses the lowest optimized peak first. Peak RSS is the most RAM held by the process "
    "in one separate run. W1 reads a 605 MiB file. That is the input size. Buffered file data "
    "can stay in the system cache outside the process. The top bar shows baseline RAM and the lower bar shows optimized RAM. Shorter is better on this log scale.",
    "Each axis runs from 0 to 10. Avg includes all six axes, including Agent Flow and Ergonomics. "
    "Only throughput and compile scores use measured times. The other four are editorial ratings.",
    "Each label gives the score first, then estimated tokens in thousands. The score averages speed "
    "and safety. Larger dots mean more compile attempts. Token estimates come from older notes.",
    "Each column adds nine scores out of 10 for a total out of 90. W2 and W3 use speed alone. "
    "Memory counts for 15% of W1, 30% of W5 and 10% of W6. Stripped size counts for 25% of W5. "
    "Speed supplies the remaining weight. W4 is excluded. The last three rows are editorial ratings.",
)


def check_measurements(item):
    for key in ("median_ms", "cold_compile_ms", "incr_compile_ms", "raw_bytes", "stripped_bytes", "zstd_bytes", "peak_rss_kib"):
        value = item.get(key)
        if type(value) not in (int, float) or not math.isfinite(value) or value <= 0:
            raise ValueError(f"Invalid measurement for {key}")
        if not key.endswith("_ms") and type(value) is not int:
            raise ValueError(f"Expected whole units for {key}")


def _head(labels):
    cells = "".join(f'<th scope="col">{label}</th>' for label in labels)
    return f"<thead><tr>{cells}</tr></thead>"


def _label(data, key, prefix=""):
    name = escape(data["toolchains"][key]["name"])
    return f'<th scope="row">{prefix}{name}</th>'


def _measurement_cells(samples, values, memory):
    widths = [math.log1p(value / 1024) / math.log1p(max(values) / 1024) if memory
              else min(values) / value for value in samples]
    bars = "".join(f'<i style="width:{100 * width:.3f}%"></i>' for width in widths)
    track = f'<td><span class="track" aria-hidden="true">{bars}</span></td>'
    numbers = [f"{v / 1024:.2f}" if memory else f"{v:.3f}" for v in samples]
    cells = "".join(f"<td>{value}</td>" for value in numbers)
    return track + cells


def _metric_table(data, work, memory):
    pairs = data["workloads"][work]
    metric, unit = ("peak_rss_kib", "MiB") if memory else ("median_ms", "ms")
    ranked = work != "w4_concurrent"
    keys = sorted(pairs, key=lambda k: pairs[k]["optimized"][metric] if ranked else k)
    values = [pair[phase][metric] for pair in pairs.values() for phase in PHASES]
    head = _head(["Language", "Peak RAM" if memory else "Speed", f"Baseline ({unit})", f"Optimized ({unit})"])
    rows = []
    for rank, key in enumerate(keys, 1):
        label = _label(data, key, f"#{rank} " if ranked else "")
        samples = [pairs[key][phase][metric] for phase in PHASES]
        cells = _measurement_cells(samples, values, memory)
        winner = " winner" if ranked and rank == 1 else ""
        rows.append(f'<tr class="{escape(key)}{winner}">{label}{cells}</tr>')
    return (f'<div class="plot"><table><caption>{TITLES[work]}</caption>{head}'
            f'<tbody>{"".join(rows)}</tbody></table></div>')


def measurements(data, memory=False):
    works = ("w1_ingest", "w5_edge") if memory else TITLES
    tables = "\n".join(_metric_table(data, key, memory) for key in works)
    return f'<div class="measurements">{tables}</div>'


def _build_table(data, work):
    pairs = data["workloads"][work]
    head = _head(["Language", "Build", "First (ms)", "Repeat (ms)", "Raw (bytes)",
                  "Stripped (bytes)", "Zstd (bytes)"])
    rows = []
    for key in sorted(pairs):
        for phase in PHASES:
            item = pairs[key][phase]
            check_measurements(item)
            rows.append(
                f'<tr class="{escape(key)}">{_label(data, key)}<td>{phase.title()}</td>'
                f'<td>{item["cold_compile_ms"]:.1f}</td><td>{item["incr_compile_ms"]:.1f}</td>'
                f'<td>{item["raw_bytes"]:,}</td><td>{item["stripped_bytes"]:,}</td>'
                f'<td>{item["zstd_bytes"]:,}</td></tr>'
            )
    opened = " open" if work == "w1_ingest" else ""
    return f"""<details{opened}><summary>{TITLES[work]}</summary>
      <div class="build-scroll" tabindex="0" role="region" aria-label="{TITLES[work]}">
        <table aria-label="{TITLES[work]} build results">{head}<tbody>{"".join(rows)}</tbody></table>
      </div></details>"""


def builds(data):
    tables = "\n".join(_build_table(data, work) for work in TITLES)
    return f"""<section class="report-card builds" id="builds">
      <h2>Compile times and binary sizes</h2>
      <p class="chart-note">First and Repeat time the same command twice without edits.
      Each is one build. Compilers may reuse cached files on either run.
      Raw is the executable after the repeat. Stripped removes symbols.
      Zstd compresses the stripped file at level 19. Lower values mean faster builds or smaller files.</p>
      {tables}
    </section>"""


def annotate(html, data):
    """Keep the original downloadable SVGs and add column labels to the web report."""
    parts = html.split('<p class="chart-note">')
    if len(parts) != len(NOTES) + 1 or html.count(METHOD) != 1 or html.count("<h2>Toolchain Matrix</h2>") != 1:
        raise ValueError("Unexpected comparison panels")
    result = parts[0]
    for index, (note, part) in enumerate(zip(NOTES, parts[1:], strict=True)):
        _, end, tail = part.partition("</p>")
        if not end or not tail.lstrip().startswith("<svg ") or tail.count("</svg>") != 1:
            raise ValueError("Unexpected chart contents")
        if index < 2:
            tail = measurements(data, memory=index == 1) + tail.partition("</svg>")[2]
        result += f'<p class="chart-note">{note}</p>' + tail
    result = result.replace("</h1>", '</h1><p><a href="#builds">Compile times and binary sizes</a> · '
                            '<a href="#method">Workloads and source code</a></p>')
    result = result.replace("<h2>Toolchain Matrix</h2>", "<h2>Toolchain Matrix</h2>"
                            '<p class="chart-note">Verified means both builds matched the expected '
                            'outputs on all six tasks. The W3 proof covers two PRPL transfer helpers.</p>')
    result = result.replace("Peak RSS Memory (Lower MiB = Less RAM)",
                            "Peak RSS Memory: Sorted Best to Worst (Lower MiB = Less RAM)")
    return result.replace(METHOD, f"""{builds(data)}
    <section class="report-card" id="method"><h2>What Each Workload Tests &amp; Methodology</h2>
      <p><a href="{SOURCE}">View all seven languages, test code and results on GitHub</a>
      · <a href="../results.json">Download raw measurements</a></p>""")
