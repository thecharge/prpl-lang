"""Render accessible measurement tables from validated engine rows and local receipts."""
from html import escape
import math
import re


def chart(title, unit, rows):
    """Use one scale per table. Exact values remain readable without graphics."""
    maximum = max(value for _, value, _ in rows)
    if maximum <= 0 or any(not math.isfinite(value) or value < 0 for _, value, _ in rows):
        raise ValueError("Invalid performance observation")
    body = "".join(
        f'<tr data-engine="{"baseline" if name.startswith("Qdrant") else "prpl"}"><th scope="row">{escape(name)}</th>'
        f'<td class="perf-metric-cell"><div class="perf-bar-row">'
        f'<div class="perf-bar-track" aria-hidden="true">'
        f'<span class="perf-bar-fill" style="width:{min(100.0, 100.0 * value / maximum):.1f}%"></span></div>'
        f'<meter class="perf-meter-sr" aria-label="{escape(name)}" max="{maximum}" value="{value}"></meter>'
        f'<span class="perf-bar-val">{value:,.3f}</span></div></td>'
        f'<td>{escape(detail)}</td></tr>'
        for name, value, detail in rows
    )
    return (f'<div class="table-scroll" tabindex="0"><table><caption>{escape(title)}</caption>'
            f'<thead><tr><th>Measurement</th><th>{escape(unit)}</th><th>Context</th></tr></thead>'
            f'<tbody>{body}</tbody></table></div>')


def comparison_charts(engines):
    imports = [
        (name + " · " + label, rows[0][field], "100,000 points")
        for field, label in (("upload", "upload"), ("uploadAndIndex", "upload and index"))
        for name, rows in engines.items()
    ]
    memory = [(name, rows[0]["peakKiB"] / 1024, f'{rows[0]["peakKiB"]:,} KiB')
              for name, rows in engines.items()]
    tables = [chart("Import time", "Seconds", imports), chart("Peak resident memory", "MiB", memory)]
    for title, unit, field, scale in (("Tail latency", "p99 in milliseconds", "p99_time", 1000),
                                     ("Throughput", "Requests per second", "rps", 1),
                                     ("Recall at ten", "Percent", "recall", 100)):
        samples = []
        for pair in zip(*engines.values(), strict=True):
            for name, row in zip(engines, pair, strict=True):
                clients = "1 client" if row["parallel"] == 1 else "100 clients"
                label = f'{name} · {clients} · ef {row["ef"]}'
                samples.append((label, row[field] * scale, "5,000 queries"))
        tables.append(chart(title, unit, samples))
    return "".join(tables)


def span_chart(receipt, title="10K · inclusive worker time"):
    lines = receipt.split("stage calls inclusive_ns mean_us\n")[1].split("index_active_ns ")[0]
    rows = []
    for line in lines.splitlines():
        stage, calls, elapsed, mean = line.split()
        if int(calls) <= 0 or abs(int(elapsed) / int(calls) / 1000 - float(mean)) > 0.000501:
            raise ValueError("Inconsistent span duration")
        rows.append((stage, int(elapsed) / 1e6, f"{calls} calls · {mean} µs each"))
    expected = {"ingest.http", "ingest.parse", "ingest.quantize", "ingest.slab_write",
                "index.plan_neighbors", "index.publish_edges", "search.parse_query",
                "search.walk_layer", "search.rerank"}
    if len(rows) != len(expected) or {row[0] for row in rows} != expected:
        raise ValueError("Missing or repeated pipeline stage")
    return chart(title, "Milliseconds", rows)


def memory_charts(folder):
    peak, drift = [], []
    for engine, filename in (("Native C11", "native.txt"), ("Tier-0 VM", "vm.txt")):
        lines = (folder / filename).read_text().splitlines()
        samples = []
        for ordinal, line in enumerate(lines, 1):
            match = re.fullmatch(rf"Indexed upload {ordinal} VmRSS KiB {{ peak: (\d+), retained: (\d+) }}", line)
            if not match or not 0 < int(match[2]) <= int(match[1]):
                raise ValueError("Invalid live memory measurement")
            samples.append((int(match[1]), int(match[2])))
        if len(samples) != 10:
            raise ValueError("Expected ten consecutive indexed uploads")
        high = max(row[0] for row in samples)
        first, last = samples[0][1], samples[-1][1]
        peak.append((engine, high / 1024, f"{high:,} KiB sampled"))
        drift.append((engine, last / 1024, f"{first:,} → {last:,} KiB ({100*(last/first-1):+.2f}%)"))
    return (chart("Ten indexed uploads · peak resident memory", "Peak MiB", peak)
            + chart("Retained after upload ten", "Final MiB", drift))


def concurrency_chart(receipt, active):
    counts = re.findall(r"^concurrent_index_spans (\d+) elapsed_ns (\d+)$", receipt, re.M)
    spans = {int(width): int(ns) for width, ns in counts}
    total = sum(width * ns for width, ns in spans.items())
    stages = re.findall(r"^index\.(?:plan_neighbors|publish_edges) \d+ (\d+) ", receipt, re.M)
    if not spans or len(spans) != len(counts) or min(spans) <= 0 or min(spans.values()) <= 0:
        raise ValueError("Missing or repeated concurrency sample")
    if sum(spans.values()) != active or len(stages) != 2 or total != sum(map(int, stages)):
        raise ValueError("Concurrency samples disagree with stage durations")
    rows = [(f"{width} active", ns / 1e9, f"{100 * ns / active:.2f}% of active time")
            for width, ns in sorted(spans.items())]
    return ("<details class='bench-disclosure' id='index-overlap'><summary>How often did segments work together?</summary>"
            "<p>Each bar shows time with that many planning or publication spans open.</p>"
            "<p>These spans include waiting. They do not measure CPU use.</p>"
            + chart("Concurrent index stages", "Seconds", rows) + "</details>")


def handler_overlap(receipt):
    observed = re.findall(r"^index_handler_overlap_ns (\d+)$", receipt, re.M)
    active = re.findall(r"^index_active_ns (\d+) ", receipt, re.M)
    if len(observed) != 1 or len(active) != 1 or int(observed[0]) > int(active[0]):
        raise ValueError("Invalid indexing overlap")
    return int(observed[0]) / 1e9


def vector_summary_table(results, imports):
    """Render a side-by-side PRPL vs Qdrant scorecard with human-readable deltas."""
    q_rows, p_rows = results
    q_total, p_total = imports
    q_rss, p_rss = q_rows[0]["peakKiB"] / 1024.0, p_rows[0]["peakKiB"] / 1024.0
    rss_ratio = q_rss / max(p_rss, 0.001)
    up_ratio = q_rows[0]["upload"] / max(p_rows[0]["upload"], 0.001)
    idx_ratio = q_total / max(p_total, 0.001)
    rows = [
        ("Peak Resident Memory (lower is better)", f"{p_rss:,.1f} MiB", f"{q_rss:,.1f} MiB",
         f"PRPL uses {rss_ratio:.2f}× less RAM"),
        ("Upload 100K × 1,536-dim Vectors (lower is better)", f'{p_rows[0]["upload"]:.3f} s',
         f'{q_rows[0]["upload"]:.3f} s', f"PRPL {up_ratio:.2f}× faster" if up_ratio >= 1.0 else f"Qdrant {1/up_ratio:.2f}× faster"),
        ("Upload + HNSW Index Build (lower is better)", f"{p_total:.3f} s", f"{q_total:.3f} s",
         f"PRPL {idx_ratio:.2f}× faster" if idx_ratio >= 1.0 else f"Qdrant {1/idx_ratio:.2f}× faster"),
    ]
    for qr, pr in zip(q_rows, p_rows, strict=True):
        clients = "1 client" if pr["parallel"] == 1 else f'{pr["parallel"]} clients'
        rps_r = pr["rps"] / max(qr["rps"], 0.001)
        p99_q, p99_p = qr["p99_time"] * 1000.0, pr["p99_time"] * 1000.0
        p99_r = p99_q / max(p99_p, 0.001)
        rows.append((
            f'Query Throughput · {clients} · ef {pr["ef"]} (higher is better)',
            f'{pr["rps"]:,.1f} req/s', f'{qr["rps"]:,.1f} req/s',
            f"PRPL {rps_r:.2f}× faster" if rps_r >= 1.0 else f"Qdrant {1/rps_r:.2f}× faster",
        ))
        rows.append((
            f'Tail Latency p99 · {clients} · ef {pr["ef"]} (lower is better)',
            f"{p99_p:.2f} ms", f"{p99_q:.2f} ms",
            f"PRPL {p99_r:.2f}× lower p99" if p99_r >= 1.0 else f"Qdrant {1/p99_r:.2f}× lower p99",
        ))
        rows.append((
            f'Recall@10 · {clients} · ef {pr["ef"]} (higher is better)',
            f'{100.0 * pr["recall"]:.2f}%', f'{100.0 * qr["recall"]:.2f}%',
            f'{100.0 * (pr["recall"] - qr["recall"]):+.2f} pp',
        ))
    body = "".join(
        f'<tr><th scope="row">{escape(m)}</th><td><strong>{escape(p)}</strong></td>'
        f'<td>{escape(q)}</td><td>{escape(d)}</td></tr>'
        for m, p, q, d in rows
    )
    return (
        "<p>DBpedia 100K benchmarks a live HTTP vector database on 100,000 1,536-dimensional embeddings with SQ8 quantization and HNSW indexing. "
        "Both engines run identical upload, index-build, and 5,000-query workloads on the same host.</p>"
        '<div class="table-scroll" tabindex="0"><table>'
        "<caption>DBpedia 100K Head-to-Head Scorecard (PRPL vs Qdrant)</caption>"
        "<thead><tr><th>Metric</th><th>PRPL</th><th>Qdrant</th><th>Delta</th></tr></thead>"
        f"<tbody>{body}</tbody></table></div>"
    )


def vector_charts(results, imports, warm, retained, folder):
    receipt = (folder / "prefix.txt").read_text()
    engines = list(zip(("Qdrant", "PRPL"), results, imports, strict=True))
    memory = sorted([(name, rows[0]["peakKiB"] / 1024, "Peak RSS") for name, rows, _ in engines], key=lambda r: r[1])
    builds = sorted([(name, total, f'Upload alone took {rows[0]["upload"]:.3f} s')
              for name, rows, total in engines], key=lambda r: r[1])
    searches = sorted([(f'{name} · {r["parallel"]} clients · ef {r["ef"]}', r["rps"],
                 f'{100*r["recall"]:.3f}% recall at ten') for name, rows, _ in engines for r in rows],
                 key=lambda r: -r[1])
    drift = [("Warm", warm / 1024, "After 10,000 searches"),
             ("Final", retained / 1024, f"{100 * (retained / warm - 1):+.2f}% change")]
    sample = re.search(r"rows=10000 upload=([\d.]+) upload_and_index=([\d.]+)", receipt)
    query = re.search(r"queries=5000 ef=64 serial_rps=([\d.]+) recall@10=([\d.]+)", receipt)
    active = re.search(r"index_active_ns (\d+) plan_publish_overlap_ns (\d+)", receipt)
    if not sample or not query or not active:
        raise ValueError("Incomplete prefix measurements")
    return "".join((
        vector_summary_table(results, imports),
        chart("DBpedia 100K · Peak Resident Memory (lower is better)", "MiB", memory),
        chart("DBpedia 100K · Upload and Indexing (lower is better)", "Seconds", builds),
        chart("DBpedia 100K · Query Throughput (higher is better)", "Requests per second", searches),
        '<details class="bench-disclosure" id="memory-retention"><summary>Deep diagnostics · Memory soak &amp; 10-upload retention</summary>',
        chart("Separate PRPL soak · 2,048 points", "Resident MiB", drift),
        "<h4>How much memory stayed after each upload?</h4>",
        "<p>Each request writes 1,024 vectors with 1,536 coordinates. The ten requests reuse point IDs and change one coordinate.</p>",
        "<p>These generated coordinates use a small set of values. Less repetitive inputs can require more memory.</p>",
        memory_charts(folder),
        '<p><a href="benchmarks/native.txt">Native samples</a> · <a href="benchmarks/vm.txt">VM samples</a></p></details>',
        '<details class="bench-disclosure" id="pipeline-profile"><summary>Deep diagnostics · 10K pipeline span profile</summary>',
        f"<p>Upload took {sample[1]} seconds. Including indexing, it took {sample[2]} seconds. "
        f"Index workers were active for {int(active[1])/1e9:.6f} seconds. "
        f"Planning and publication overlapped for {int(active[2])/1e9:.6f} seconds.</p>",
        f"<p>One client ran 5,000 queries at ef 64. It reached {query[1]} requests per second "
        f"with {100*float(query[2]):.3f}% recall.</p>",
        f"<p>Upload handling overlapped indexing for {handler_overlap(receipt):.6f} seconds. "
        "This counts time inside the handler. Network reads and decoding happen earlier.</p>",
        "<p>Stages overlap and nest. Adding their times would count some work twice.</p>",
        span_chart(receipt),
        "</details>",
        concurrency_chart(receipt, int(active[1])),
        lock_chart(folder),
    ))


def lock_chart(folder):
    """Expose the pre-change trace separately from uninstrumented qualification."""
    raw = (folder / "lock-wall.txt").read_text()
    counters = raw.split("lock_snapshot query=1 calls wait_ns hold_ns condition_sleep_and_reacquire_ns\n")[1]
    observed = counters.split("batch recv_start_ms")[0].splitlines()
    rows = []
    for line in observed:
        name, calls, wait, hold, sleep = line.split()
        cells = "".join(f'<td title="{int(ns):,} ns">{int(ns)/1e6:,.3f}</td>'
                        for ns in (wait, hold, sleep))
        rows.append(f'<tr><th scope="row">{escape(name)}</th><td>{int(calls):,}</td>{cells}</tr>')
    batches = raw.split("http_reply_ms\n")[1].split("job segment")[0].splitlines()
    jobs = raw.split("swap_ms\n")[1].split("lock_snapshot query=5000")[0].splitlines()
    if len(batches) != 10 or len(observed) != 7 or not jobs:
        raise ValueError("Incomplete lock observations")
    early = sum(float(line.split()[4]) < float(line.split()[3]) for line in batches)
    return "".join((
        '<details class="bench-disclosure" id="lock-trace"><summary>Where did workers wait during indexing?</summary>',
        f'<p>The earlier build replied before recording queue admission on {early} of ten uploads. ',
        f'The trace includes {len(jobs)} segment jobs.</p>',
        '<p>Times below add work across threads. They can exceed elapsed time. Hover over a duration for nanoseconds.</p>',
        '<p>Condition waits include idle time and lock reacquisition. They do not measure contention alone.</p>',
        '<div class="table-scroll" tabindex="0"><table><caption>Before the first search · milliseconds</caption>',
        '<thead><tr><th>Lock</th><th>Calls</th><th>Wait</th><th>Held</th><th>Condition wait</th></tr></thead>',
        '<tbody>', *rows, '</tbody></table></div>',
        '<p>The catalog protects board access. This memory-only run performed no journal writes.</p>',
        '<a href="benchmarks/lock-wall.txt">Download all batch times, worker times and lock counters</a></details>',
    ))
