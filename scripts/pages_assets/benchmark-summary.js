import { T, MONO, SANS, svgEl, clear, runColor, makeKpiCard } from "./benchmark-chart.js";

export function renderKpis(report) {
  const grid = document.getElementById("bench-kpis");
  if (!grid) return;
  clear(grid);

  const local = report.runs.find((r) => r.id === "prpl_local_14m");
  const dist = report.runs.find((r) => r.id === "prpl_distributed_2c_14m");
  const jqNdjson = report.runs.find((r) => r.id === "jq_ndjson");
  const jqDom = report.runs.find((r) => r.id === "jq_dom_14m");

  const cards = [
    {
      label: "Dataset Size (Exact Parity)",
      value: `${report.dataset.size_mb.toFixed(0)} MiB`,
      sub: `${report.dataset.lines.toLocaleString()} NDJSON lines | ${(report.dataset.matches ?? report.dataset.expected_matches).toLocaleString()} matches`,
      tone: "signal",
    },
    {
      label: "Local: PRPL (14 MB Cap)",
      value: `${local.peak_rss_mb.toFixed(2)} MB RSS`,
      sub: `${local.throughput_mb_s.toFixed(1)} MB/s (${(local.throughput_mb_s / jqNdjson.throughput_mb_s).toFixed(1)}x vs jq NDJSON)`,
      tone: "focus",
    },
    {
      label: "Distributed: 2-Node @stage TCP",
      value: `${dist.peak_rss_mb.toFixed(2)} MB max/node`,
      sub: `Coord ${dist.coord_peak_rss_mb.toFixed(2)} MB | Worker ${dist.worker_peak_rss_mb.toFixed(2)} MB | ${dist.throughput_mb_s.toFixed(1)} MB/s`,
      tone: "growth",
    },
    {
      label: "jq -s DOM Slurp (14 MB Cap)",
      value: jqDom.oom_killed ? "OOM-KILLED (137)" : `${jqDom.peak_rss_mb} MB`,
      sub: `SIGKILL in ${jqDom.wall_ms} ms under --memory=14m`,
      tone: "failure",
    },
  ];

  for (const c of cards) {
    grid.appendChild(makeKpiCard(c.label, c.value, c.sub, c.tone));
  }
}

export function renderBarCharts(report) {
  // 1. Peak RSS Chart with 14 MB red dashed ceiling
  const rssHost = document.getElementById("chart-rss");
  if (rssHost) {
    clear(rssHost);
    const runs = report.runs;
    const w = 780;
    const rowH = 46;
    const padL = 268;
    const padR = 116;
    const padT = 30;
    const h = padT + runs.length * rowH + 28;
    const maxMb = 16.0;
    const chartW = w - padL - padR;

    const svg = svgEl("svg", {
      viewBox: `0 0 ${w} ${h}`,
      class: "bench-svg",
      role: "img",
      "aria-label": "Peak RSS comparison chart",
    });

    // Subtle vertical reference ticks
    for (const tick of [0, 4, 8, 12, 16]) {
      const tx = padL + (tick / maxMb) * chartW;
      svg.appendChild(
        svgEl("line", {
          x1: tx,
          y1: padT - 6,
          x2: tx,
          y2: h - 22,
          stroke: T.line,
          "stroke-opacity": 0.35,
          "stroke-width": 1,
        }),
      );
      svg.appendChild(
        svgEl(
          "text",
          {
            x: tx,
            y: h - 7,
            fill: T.dim,
            "font-size": 10.5,
            "font-family": MONO,
            "text-anchor": "middle",
          },
          `${tick} MB`,
        ),
      );
    }

    // 14 MB limit threshold line (role: failure)
    const limitX = padL + (14.0 / maxMb) * chartW;
    svg.appendChild(
      svgEl("line", {
        x1: limitX,
        y1: padT - 12,
        x2: limitX,
        y2: h - 22,
        stroke: T.red,
        "stroke-width": 1.8,
        "stroke-dasharray": "5 4",
      }),
    );
    svg.appendChild(
      svgEl(
        "text",
        {
          x: limitX - 6,
          y: 14,
          fill: T.red,
          "font-size": 11,
          "font-family": MONO,
          "text-anchor": "end",
          "font-weight": 700,
        },
        "14.0 MB Hard Cap",
      ),
    );

    runs.forEach((r, i) => {
      const y = padT + i * rowH;
      // Track background
      svg.appendChild(
        svgEl("rect", {
          x: padL,
          y: y + 7,
          width: chartW,
          height: 22,
          rx: 2,
          fill: T.paper,
          stroke: T.line,
          "stroke-opacity": 0.35,
          "stroke-width": 1,
        }),
      );
      svg.appendChild(
        svgEl(
          "text",
          {
            x: padL - 12,
            y: y + 22,
            fill: T.ink,
            "font-size": 12,
            "font-family": SANS,
            "text-anchor": "end",
          },
          r.label,
        ),
      );
      const val = Number(r.peak_rss_mb || 0);
      const bw = Math.max(4, (Math.min(maxMb, val) / maxMb) * chartW);
      const fill = runColor(r);
      svg.appendChild(
        svgEl("rect", {
          x: padL,
          y: y + 7,
          width: bw,
          height: 22,
          rx: 2,
          fill,
          class: `bench-bar bar-d${Math.min(i, 8)}`,
        }),
      );
      const lbl = r.oom_killed ? "OOM (exit 137)" : `${val.toFixed(2)} MB`;
      svg.appendChild(
        svgEl(
          "text",
          {
            x: padL + bw + 8,
            y: y + 22,
            fill: r.oom_killed ? T.red : T.ink,
            "font-size": 11.5,
            "font-family": MONO,
            "font-weight": 600,
          },
          lbl,
        ),
      );
    });
    rssHost.appendChild(svg);
  }

  // 2. Throughput (MB/s) Chart
  const tpHost = document.getElementById("chart-throughput");
  if (tpHost) {
    clear(tpHost);
    const runs = report.runs;
    const w = 780;
    const rowH = 46;
    const padL = 268;
    const padR = 116;
    const padT = 20;
    const h = padT + runs.length * rowH + 28;
    const maxTp = Math.max(...runs.map((r) => Number(r.throughput_mb_s || 0)), 400);
    const chartW = w - padL - padR;

    const svg = svgEl("svg", {
      viewBox: `0 0 ${w} ${h}`,
      class: "bench-svg",
      role: "img",
      "aria-label": "Throughput MB/s comparison chart",
    });

    const step = Math.ceil(maxTp / 4 / 50) * 50;
    for (let tick = 0; tick <= maxTp; tick += step) {
      const tx = padL + (tick / maxTp) * chartW;
      svg.appendChild(
        svgEl("line", {
          x1: tx,
          y1: padT,
          x2: tx,
          y2: h - 22,
          stroke: T.line,
          "stroke-opacity": 0.35,
          "stroke-width": 1,
        }),
      );
      svg.appendChild(
        svgEl(
          "text",
          {
            x: tx,
            y: h - 7,
            fill: T.dim,
            "font-size": 10.5,
            "font-family": MONO,
            "text-anchor": "middle",
          },
          `${tick}`,
        ),
      );
    }

    runs.forEach((r, i) => {
      const y = padT + i * rowH;
      svg.appendChild(
        svgEl("rect", {
          x: padL,
          y: y + 7,
          width: chartW,
          height: 22,
          rx: 2,
          fill: T.paper,
          stroke: T.line,
          "stroke-opacity": 0.35,
          "stroke-width": 1,
        }),
      );
      svg.appendChild(
        svgEl(
          "text",
          {
            x: padL - 12,
            y: y + 22,
            fill: T.ink,
            "font-size": 12,
            "font-family": SANS,
            "text-anchor": "end",
          },
          r.label,
        ),
      );
      const tp = Number(r.throughput_mb_s || 0);
      const bw = Math.max(4, (tp / maxTp) * chartW);
      const fill = runColor(r);
      svg.appendChild(
        svgEl("rect", {
          x: padL,
          y: y + 7,
          width: bw,
          height: 22,
          rx: 2,
          fill,
          class: `bench-bar bar-d${Math.min(i, 8)}`,
        }),
      );
      const lbl = r.oom_killed ? "0 MB/s (OOM)" : `${tp.toFixed(1)} MB/s`;
      svg.appendChild(
        svgEl(
          "text",
          {
            x: padL + bw + 8,
            y: y + 22,
            fill: r.oom_killed ? T.red : T.ink,
            "font-size": 11.5,
            "font-family": MONO,
            "font-weight": 600,
          },
          lbl,
        ),
      );
    });
    tpHost.appendChild(svg);
  }
}
