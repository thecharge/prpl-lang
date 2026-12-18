"""Render only complete, matched HTTP routing measurements."""
from html import escape
import json
import math


def router_table(path):
    report = json.loads(path.read_text())
    rows = report["results"]
    names = ["Go ServeMux", "Express", "Hono", "PRPL off", "PRPL stream"]
    if [row["name"] for row in rows] != names or report["warmup"] != 1000:
        raise ValueError("Incomplete router comparison")
    maximum = max(row["rps"] for row in rows)
    body = "".join(render_result(row, maximum) for row in rows)
    host = report["host"]
    difference = 100 * (rows[-1]["rps"] / rows[-2]["rps"] - 1)
    return f"""<section class="bench-panel" id="router-lab">
      <h2>HTTP routing</h2>
      <p>Sixteen clients reuse connections. Each server answers 1,000 warmup requests and 10,000 measured requests.</p>
      <p>The client checks every status and body across five paths, including missing routes.</p>
      <div class="table-scroll" tabindex="0">
        <table><caption>Loopback HTTP/1.1 · latency in milliseconds</caption>
        <thead><tr><th>Server</th><th>Requests/s</th><th>P50</th><th>P95</th><th>P99</th>
        <th>Peak MiB</th><th>Retained change</th><th>Binary KiB</th></tr></thead>
        <tbody>{body}</tbody></table>
      </div>
      <p>Trace streaming changed PRPL throughput by {difference:+.1f}% in this run.
      The client checked 11,000 distinct dispatch spans, including warmup.</p>
      <p>P99 means 99 requests in 100 finished within that time. The client shares the server’s CPU.</p>
      <details><summary>Test setup and reproduction</summary>
      <p>{escape(host["cpu"])} · {host["threads"]} threads · Linux {escape(host["kernel"])} · Node {escape(host["node"])}</p>
      <p>RSS samples use a ten-millisecond timer. Retained change compares the last sample with warmup.</p>
      <p>Go and PRPL sizes cover their executables. Express and Hono use Node, so those cells stay empty.</p>
      <p>Run from the repository root with the release compiler, Go, GCC and npm installed.</p>
      <pre><code>./benchmarks/router/run.sh</code></pre>
      </details><p><a href="benchmarks/routers.json" download>Download the router measurements</a></p>
    </section>"""


def render_result(row, maximum):
    expected = 11000 if row["name"] == "PRPL stream" else 0
    if (row["clients"], row["count"], row["dispatch_spans"]) != (16, 10000, expected):
        raise ValueError("Unexpected router sample or span count")
    times = [row[f"p{q}_ms"] for q in (50, 95, 99)]
    values = [*times, row["rps"], row["warmKiB"], row["finalKiB"], row["peakKiB"]]
    if times != sorted(times) or any(not math.isfinite(x) or x <= 0 for x in values):
        raise ValueError("Invalid router measurements")
    if row["peakKiB"] < max(row["warmKiB"], row["finalKiB"]):
        raise ValueError("Peak memory below endpoint sample")
    delta = 100 * (row["finalKiB"] / row["warmKiB"] - 1)
    size = f'{row["binary_bytes"]/1024:,.1f}' if row["binary_bytes"] else "—"
    cells = "".join(f"<td>{value:.3f}</td>" for value in times)
    rate = row["rps"]
    name = escape(row["name"])
    return (f'<tr><th scope="row">{name}</th><td><meter aria-label="{name}" '
            f'max="{maximum}" value="{rate}"></meter>{rate:,.0f}</td>{cells}'
            f'<td>{row["peakKiB"]/1024:.2f}</td><td>{delta:+.2f}%</td><td>{size}</td></tr>')
