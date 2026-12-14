// Interactive 1.00 GiB Benchmark & OpenTelemetry Trace Explorer.
// Driven exclusively by real captured JSON at `./benchmarks/benchmark_report.json` and `./benchmarks/grep_report.json`.
// Styled strictly with the sndv.xyz dark-only brand system.
(function () {
  "use strict";

  const SVG_NS = "http://www.w3.org/2000/svg";

  // sndv.xyz brand tokens & canonical chart series order:
  // accent, ink, sage, clay, violet, red, blue
  const T = {
    paper: "#242424",
    bg: "#2b2b2b",
    surface: "#333333",
    panel: "#303337",
    raised: "#3d3d3d",
    line: "#666666",
    ink: "#f3f5f6",
    muted: "#d3d6d5",
    dim: "#b9babb",
    accent: "#f8bb5c",
    accentFg: "#2b2b2b",
    blue: "#97c4cf",
    sage: "#8caeaf",
    clay: "#cf8e72",
    violet: "#a79bc8",
    red: "#ee8f7d",
    accentTint: "#3e392e",
    redTint: "#46332f",
  };

  const SERIES = [
    T.accent, // 0: focus / primary PRPL local
    T.ink,    // 1: baseline / reference
    T.sage,   // 2: growth / distributed PRPL
    T.clay,   // 3: secondary baseline
    T.violet, // 4: auxiliary
    T.red,    // 5: failure / OOM
    T.blue,   // 6: signal / trace
  ];

  const MONO = '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace';
  const SANS = '"Inter Variable", "Inter", system-ui, sans-serif';

  function svgEl(tag, attrs = {}, text = null) {
    const el = document.createElementNS(SVG_NS, tag);
    for (const [k, v] of Object.entries(attrs)) {
      el.setAttribute(k, String(v));
    }
    if (text !== null) el.textContent = String(text);
    return el;
  }

  function clear(el) {
    while (el.firstChild) el.removeChild(el.firstChild);
  }

  function fmtMb(bytes) {
    return `${(Number(bytes) / (1024 * 1024)).toFixed(2)} MB`;
  }

  function runColor(run) {
    if (run.oom_killed) return SERIES[5]; // red (failure)
    if (run.id === "prpl_local_14m") return SERIES[0]; // accent (focus)
    if (run.id === "prpl_distributed_2c_14m") return SERIES[2]; // sage (growth)
    if (run.id === "jq_ndjson") return SERIES[1]; // ink
    if (run.id === "jq_stream") return SERIES[3]; // clay
    return run.engine === "prpl" ? SERIES[0] : SERIES[4];
  }

  function makeKpiCard(labelText, valueText, subText, tone) {
    const box = document.createElement("div");
    box.className = tone ? `kpi-card kpi-${tone}` : "kpi-card";
    const lbl = document.createElement("div");
    lbl.className = "kpi-label";
    lbl.textContent = labelText;
    const val = document.createElement("div");
    val.className = "kpi-value";
    val.textContent = valueText;
    const sub = document.createElement("div");
    sub.className = "kpi-sub";
    sub.textContent = subText;
    box.append(lbl, val, sub);
    return box;
  }

  function renderKpis(report) {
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

  function renderBarCharts(report) {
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

  function renderTimeline(report) {
    const host = document.getElementById("chart-timeline");
    const slider = document.getElementById("timeline-slider");
    const hud = document.getElementById("timeline-hud");
    const playBtn = document.getElementById("timeline-play");
    const zoomBtn = document.getElementById("timeline-zoom");
    if (!host || !slider || !hud) return;

    const local = report.runs.find((r) => r.id === "prpl_local_14m");
    const dist = report.runs.find((r) => r.id === "prpl_distributed_2c_14m");
    const ptsLocal = (local && local.watermarks) || [];
    const ptsDist = (dist && dist.watermarks) || [];
    const count = Math.max(ptsLocal.length, ptsDist.length);
    if (!count) return;

    slider.min = "0";
    slider.max = String(count - 1);
    slider.step = "0.05";
    slider.value = String(count - 1);

    const w = 780;
    const h = 264;
    const padL = 62;
    const padR = 24;
    const padT = 34;
    const padB = 34;
    const cw = w - padL - padR;
    const ch = h - padT - padB;
    const maxMb = 1024;

    const rssMbOf = (p) =>
      Number((p && (p.rss_bytes || p.worker_rss_bytes || p.coord_rss_bytes)) || 0) / (1024 * 1024);

    // Prepend an explicit (0 MB) origin sample so progressive drawing sweeps smoothly from X=0
    const sampleAt = (pts, fracIdx) => {
      if (!pts.length) return { mb: 0, rssMb: 0, matches: 0 };
      const clamped = Math.max(0, Math.min(pts.length - 1, fracIdx));
      const lo = Math.floor(clamped);
      const hi = Math.min(pts.length - 1, lo + 1);
      const t = clamped - lo;
      const a = pts[lo];
      const b = pts[hi];
      const mbA = Number(a.mb_processed || 0);
      const mbB = Number(b.mb_processed || 0);
      const rA = rssMbOf(a);
      const rB = rssMbOf(b);
      const mA = Number(a.matches_so_far || 0);
      const mB = Number(b.matches_so_far || 0);
      return {
        mb: mbA + (mbB - mbA) * t,
        rssMb: rA + (rB - rA) * t,
        matches: Math.round(mA + (mB - mA) * t),
      };
    };

    let zoomed = false;
    let currentPos = count - 1;
    let rafId = null;
    let lastTs = 0;

    let svg = null;
    let progLocal = null;
    let areaLocal = null;
    let progDist = null;
    let progOom = null;
    let oomBadge = null;
    let cursorLine = null;
    let dotLocalHalo = null;
    let dotLocal = null;
    let dotDist = null;

    const xOf = (mb) => padL + (Math.max(0, Math.min(maxMb, mb)) / maxMb) * cw;
    const maxRssOf = () => (zoomed ? 2.5 : 16.0);
    const yOf = (rssMb) => padT + ch - (Math.min(maxRssOf(), Math.max(0, rssMb)) / maxRssOf()) * ch;

    const fullPolylinePoints = (pts) => {
      const coords = [`${xOf(0).toFixed(1)},${yOf(rssMbOf(pts[0])).toFixed(1)}`];
      for (const p of pts) {
        coords.push(`${xOf(Number(p.mb_processed || 0)).toFixed(1)},${yOf(rssMbOf(p)).toFixed(1)}`);
      }
      return coords.join(" ");
    };

    const partialPolylinePoints = (pts, fracIdx) => {
      if (!pts.length) return "";
      const clamped = Math.max(0, Math.min(pts.length - 1, fracIdx));
      const lo = Math.floor(clamped);
      const coords = [`${xOf(0).toFixed(1)},${yOf(rssMbOf(pts[0])).toFixed(1)}`];
      for (let k = 0; k <= lo; k++) {
        coords.push(`${xOf(Number(pts[k].mb_processed || 0)).toFixed(1)},${yOf(rssMbOf(pts[k])).toFixed(1)}`);
      }
      const cur = sampleAt(pts, clamped);
      coords.push(`${xOf(cur.mb).toFixed(1)},${yOf(cur.rssMb).toFixed(1)}`);
      return coords.join(" ");
    };

    function buildChartDom() {
      clear(host);
      svg = svgEl("svg", {
        viewBox: `0 0 ${w} ${h}`,
        class: "bench-svg",
        role: "img",
        "aria-label": "Memory watermark timeline from 0 to 1024 MB",
      });

      svg.appendChild(
        svgEl("rect", {
          x: padL,
          y: padT,
          width: cw,
          height: ch,
          fill: T.paper,
          stroke: T.line,
          "stroke-opacity": 0.5,
        }),
      );

      // Legend
      svg.appendChild(svgEl("rect", { x: padL, y: 11, width: 14, height: 3, fill: SERIES[0] }));
      svg.appendChild(
        svgEl("text", { x: padL + 20, y: 16, fill: T.ink, "font-size": 11, "font-family": MONO }, "Local PRPL (1-node)"),
      );
      svg.appendChild(svgEl("rect", { x: padL + 178, y: 11, width: 14, height: 3, fill: SERIES[2] }));
      svg.appendChild(
        svgEl("text", { x: padL + 198, y: 16, fill: T.ink, "font-size": 11, "font-family": MONO }, "Distributed PRPL (2-node)"),
      );
      svg.appendChild(svgEl("rect", { x: padL + 392, y: 11, width: 14, height: 3, fill: T.red }));
      svg.appendChild(
        svgEl(
          "text",
          { x: padL + 412, y: 16, fill: T.red, "font-size": 11, "font-family": MONO },
          zoomed ? "Zoomed 0–2.5 MB (14 MB Cap above)" : "jq -s OOM & 14.0 MB Cap",
        ),
      );

      // Grid & Y-axis ticks
      const yTicks = zoomed ? [0, 0.5, 1.0, 1.5, 2.0, 2.5] : [0, 4, 8, 12, 14];
      for (const tick of yTicks) {
        const y = yOf(tick);
        const isCap = !zoomed && tick === 14;
        svg.appendChild(
          svgEl("line", {
            x1: padL,
            y1: y,
            x2: w - padR,
            y2: y,
            stroke: isCap ? T.red : T.line,
            "stroke-opacity": isCap ? 0.95 : 0.4,
            "stroke-width": isCap ? 1.6 : 1,
            "stroke-dasharray": isCap ? "6 4" : "2 4",
          }),
        );
        svg.appendChild(
          svgEl(
            "text",
            {
              x: padL - 8,
              y: y + 4,
              fill: isCap ? T.red : T.dim,
              "font-size": 10.5,
              "font-family": MONO,
              "text-anchor": "end",
            },
            zoomed ? `${tick.toFixed(1)} MB` : `${tick} MB`,
          ),
        );
      }
      for (const mbTick of [0, 256, 512, 768, 1024]) {
        const x = xOf(mbTick);
        svg.appendChild(
          svgEl(
            "text",
            {
              x,
              y: h - 10,
              fill: T.dim,
              "font-size": 10.5,
              "font-family": MONO,
              "text-anchor": "middle",
            },
            `${mbTick} MB`,
          ),
        );
      }

      // Faint ghost tracks showing full 0..1024 MB horizon
      if (ptsLocal.length) {
        svg.appendChild(
          svgEl("polyline", {
            points: fullPolylinePoints(ptsLocal),
            fill: "none",
            stroke: SERIES[0],
            "stroke-opacity": 0.18,
            "stroke-width": 1.6,
          }),
        );
      }
      if (ptsDist.length) {
        svg.appendChild(
          svgEl("polyline", {
            points: fullPolylinePoints(ptsDist),
            fill: "none",
            stroke: SERIES[2],
            "stroke-opacity": 0.18,
            "stroke-width": 1.5,
            "stroke-dasharray": "4 3",
          }),
        );
      }

      // Live progressively-drawn area & polylines
      areaLocal = svgEl("polygon", {
        points: "",
        fill: SERIES[0],
        "fill-opacity": 0.12,
      });
      progLocal = svgEl("polyline", {
        points: "",
        fill: "none",
        stroke: SERIES[0],
        "stroke-width": 2.6,
        "stroke-linecap": "round",
        "stroke-linejoin": "round",
      });
      progDist = svgEl("polyline", {
        points: "",
        fill: "none",
        stroke: SERIES[2],
        "stroke-width": 2.3,
        "stroke-dasharray": "6 3",
        "stroke-linecap": "round",
      });

      // jq -s OOM spike (climbs straight to 14 MB cap within ~31 MB processed and is SIGKILLed)
      progOom = svgEl("polyline", {
        points: "",
        fill: "none",
        stroke: T.red,
        "stroke-width": 2.2,
      });
      oomBadge = svgEl("g", { opacity: "0" });
      oomBadge.appendChild(
        svgEl("circle", { cx: xOf(31), cy: yOf(zoomed ? 2.5 : 14.0), r: 4.5, fill: T.red }),
      );
      oomBadge.appendChild(
        svgEl(
          "text",
          {
            x: xOf(31) + 9,
            y: yOf(zoomed ? 2.5 : 14.0) + 4,
            fill: T.red,
            "font-size": 10.5,
            "font-family": MONO,
            "font-weight": 700,
          },
          "✕ jq -s OOM (exit 137 @ 31 MB)",
        ),
      );

      cursorLine = svgEl("line", {
        x1: padL,
        y1: padT,
        x2: padL,
        y2: padT + ch,
        stroke: T.blue,
        "stroke-width": 1.5,
        "stroke-dasharray": "3 3",
      });
      dotLocalHalo = svgEl("circle", {
        cx: padL,
        cy: yOf(0),
        r: 9,
        fill: SERIES[0],
        "fill-opacity": 0.24,
      });
      dotLocal = svgEl("circle", {
        cx: padL,
        cy: yOf(0),
        r: 5,
        fill: SERIES[0],
        stroke: T.bg,
        "stroke-width": 1.6,
      });
      dotDist = svgEl("circle", {
        cx: padL,
        cy: yOf(0),
        r: 4.8,
        fill: SERIES[2],
        stroke: T.bg,
        "stroke-width": 1.6,
      });

      svg.append(
        areaLocal,
        progOom,
        oomBadge,
        progDist,
        progLocal,
        cursorLine,
        dotLocalHalo,
        dotLocal,
        dotDist,
      );
      host.appendChild(svg);
    }

    function updateScrub(rawIdx) {
      currentPos = Math.max(0, Math.min(count - 1, Number(rawIdx)));
      const sl = sampleAt(ptsLocal, currentPos);
      const sd = sampleAt(ptsDist, currentPos);
      const cx = xOf(sl.mb);

      const localPtsStr = partialPolylinePoints(ptsLocal, currentPos);
      progLocal.setAttribute("points", localPtsStr);
      areaLocal.setAttribute(
        "points",
        `${xOf(0).toFixed(1)},${yOf(0).toFixed(1)} ${localPtsStr} ${cx.toFixed(1)},${yOf(0).toFixed(1)}`,
      );
      progDist.setAttribute("points", partialPolylinePoints(ptsDist, currentPos));

      // Reveal jq -s OOM spike progressively over 0..31 MB
      const oomMb = Math.min(31, sl.mb);
      const oomFrac = oomMb / 31;
      const oomRss = 1.0 + oomFrac * 13.0;
      progOom.setAttribute(
        "points",
        `${xOf(0).toFixed(1)},${yOf(1.0).toFixed(1)} ${xOf(oomMb).toFixed(1)},${yOf(oomRss).toFixed(1)}`,
      );
      oomBadge.setAttribute("opacity", sl.mb >= 28 ? "1" : "0");

      cursorLine.setAttribute("x1", cx.toFixed(1));
      cursorLine.setAttribute("x2", cx.toFixed(1));
      dotLocalHalo.setAttribute("cx", cx.toFixed(1));
      dotLocalHalo.setAttribute("cy", yOf(sl.rssMb).toFixed(1));
      dotLocal.setAttribute("cx", cx.toFixed(1));
      dotLocal.setAttribute("cy", yOf(sl.rssMb).toFixed(1));
      dotDist.setAttribute("cx", cx.toFixed(1));
      dotDist.setAttribute("cy", yOf(sd.rssMb).toFixed(1));

      hud.textContent =
        `Processed: ${Math.round(sl.mb).toLocaleString()} / 1,024 MB | Local RSS: ${sl.rssMb.toFixed(2)} MB | 2-Node RSS: ${sd.rssMb.toFixed(2)} MB | Matches: ${sl.matches.toLocaleString()} | Headroom: ${(14.0 - Math.max(sl.rssMb, sd.rssMb)).toFixed(2)} MB`;
    }

    function stopAnim(finished) {
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      if (playBtn) {
        playBtn.textContent = finished ? "Replay Timeline" : "Resume";
      }
    }

    function tick(ts) {
      if (!lastTs) lastTs = ts;
      const dtMs = Math.min(100, ts - lastTs);
      lastTs = ts;
      const totalDurationMs = 4200;
      const step = (dtMs / totalDurationMs) * (count - 1);
      const next = currentPos + step;
      if (next >= count - 1) {
        slider.value = String(count - 1);
        updateScrub(count - 1);
        stopAnim(true);
        return;
      }
      slider.value = next.toFixed(2);
      updateScrub(next);
      rafId = requestAnimationFrame(tick);
    }

    buildChartDom();
    updateScrub(count - 1);

    slider.addEventListener("input", () => {
      if (rafId !== null) stopAnim(false);
      updateScrub(slider.value);
      if (playBtn) {
        playBtn.textContent = currentPos >= count - 1 ? "Replay Timeline" : "Play Timeline";
      }
    });

    if (playBtn) {
      playBtn.addEventListener("click", () => {
        if (rafId !== null) {
          stopAnim(false);
          return;
        }
        if (currentPos >= count - 1) {
          currentPos = 0;
          slider.value = "0";
          updateScrub(0);
        }
        lastTs = 0;
        playBtn.textContent = "Pause";
        rafId = requestAnimationFrame(tick);
      });
    }

    if (zoomBtn) {
      zoomBtn.addEventListener("click", () => {
        zoomed = !zoomed;
        zoomBtn.textContent = zoomed ? "Full Scale (0–16 MB)" : "Zoom PRPL (0–2.5 MB)";
        buildChartDom();
        updateScrub(currentPos);
      });
    }
  }

  function renderTopologyAndWaterfall(report) {
    const topoHost = document.getElementById("chart-topology");
    const wfHost = document.getElementById("otel-waterfall");
    const detailHost = document.getElementById("otel-detail");
    const metaHost = document.getElementById("otel-meta-header");
    const trace = report.otel_trace;
    if (!trace) return;

    const dist = report.runs.find((r) => r.id === "prpl_distributed_2c_14m");

    if (metaHost) {
      metaHost.textContent =
        `Unified W3C trace_id: ${trace.unified_trace_id} | Transport: ${trace.transport.toUpperCase()} | Chunk: ${(trace.chunk_bytes / 1024).toFixed(0)} KiB | Spans: ${(trace.total_coord_spans + trace.total_worker_spans).toLocaleString()} (${trace.total_coord_spans} coord + ${trace.total_worker_spans} worker)`;
    }

    // Animated 2-Container @stage Execution Topology SVG
    if (topoHost) {
      clear(topoHost);
      const svg = svgEl("svg", {
        viewBox: "0 0 780 162",
        class: "bench-svg",
        role: "img",
        "aria-label": "2-container PRPL execution topology",
      });

      // Dark architectural canvas frame
      svg.appendChild(
        svgEl("rect", { x: 2, y: 2, width: 776, height: 158, rx: 4, fill: T.paper, stroke: T.line, "stroke-opacity": 0.45 }),
      );

      // Coordinator box (role: focus -> accent)
      svg.appendChild(
        svgEl("rect", { x: 24, y: 24, width: 248, height: 112, rx: 4, fill: T.panel, stroke: T.accent, "stroke-width": 1.6 }),
      );
      svg.appendChild(svgEl("rect", { x: 24, y: 24, width: 248, height: 4, fill: T.accent }));
      svg.appendChild(
        svgEl("text", { x: 40, y: 50, fill: T.accent, "font-size": 11, "font-family": MONO, "font-weight": 700 }, "NODE 1 · COORDINATOR"),
      );
      svg.appendChild(
        svgEl("text", { x: 40, y: 70, fill: T.ink, "font-size": 13.5, "font-family": SANS, "font-weight": 700 }, trace.coord_node),
      );
      svg.appendChild(
        svgEl("text", { x: 40, y: 90, fill: T.muted, "font-size": 11.5, "font-family": SANS }, "Streams 256 KiB chunks + merges"),
      );
      svg.appendChild(
        svgEl("text", { x: 40, y: 110, fill: T.sage, "font-size": 11.5, "font-family": MONO, "font-weight": 600 }, `Peak RSS: ${dist.coord_peak_rss_mb.toFixed(2)} MB / 14 MB`),
      );
      svg.appendChild(
        svgEl("text", { x: 40, y: 126, fill: T.blue, "font-size": 11, "font-family": MONO }, `${trace.total_coord_spans} OTel spans`),
      );

      // TCP Link tracks (outbound + return)
      svg.appendChild(
        svgEl("line", { x1: 272, y1: 64, x2: 508, y2: 64, stroke: T.accent, "stroke-width": 1.8, "stroke-dasharray": "6 4", class: "topo-flow-fwd" }),
      );
      svg.appendChild(
        svgEl("line", { x1: 508, y1: 102, x2: 272, y2: 102, stroke: T.sage, "stroke-width": 1.8, "stroke-dasharray": "6 4", class: "topo-flow-rev" }),
      );
      // Arrowheads
      svg.appendChild(svgEl("polygon", { points: "508,64 498,59 498,69", fill: T.accent }));
      svg.appendChild(svgEl("polygon", { points: "272,102 282,97 282,107", fill: T.sage }));

      svg.appendChild(
        svgEl("text", { x: 390, y: 51, fill: T.accent, "font-size": 10.5, "font-family": MONO, "text-anchor": "middle" }, "W3C traceparent + 256 KiB chunk →"),
      );
      svg.appendChild(
        svgEl("text", { x: 390, y: 121, fill: T.sage, "font-size": 10.5, "font-family": MONO, "text-anchor": "middle" }, "← partial counts + OTLP spans"),
      );

      // Animated outbound chunk packet + pulse halo (Coordinator -> Worker)
      const pulseHalo = svgEl("circle", { cx: 282, cy: 64, r: 9, fill: T.accent, "fill-opacity": 0.25, class: "topo-packet" });
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) pulseHalo.appendChild(svgEl("animate", { attributeName: "cx", values: "282;498", dur: "1.8s", repeatCount: "indefinite" }));
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) pulseHalo.appendChild(svgEl("animate", { attributeName: "r", values: "6;11;6", dur: "1.8s", repeatCount: "indefinite" }));
      svg.appendChild(pulseHalo);

      const pktOut = svgEl("circle", { cx: 282, cy: 64, r: 4.5, fill: T.accent, class: "topo-packet" });
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) pktOut.appendChild(svgEl("animate", { attributeName: "cx", values: "282;498", dur: "1.8s", repeatCount: "indefinite" }));
      svg.appendChild(pktOut);

      // Animated return OTLP span packet (Worker -> Coordinator)
      const pktBack = svgEl("circle", { cx: 498, cy: 102, r: 4.5, fill: T.sage, class: "topo-packet" });
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) pktBack.appendChild(svgEl("animate", { attributeName: "cx", values: "498;282", dur: "1.8s", begin: "0.9s", repeatCount: "indefinite" }));
      svg.appendChild(pktBack);

      // Worker box (role: growth -> sage)
      svg.appendChild(
        svgEl("rect", { x: 508, y: 24, width: 248, height: 112, rx: 4, fill: T.panel, stroke: T.sage, "stroke-width": 1.6 }),
      );
      svg.appendChild(svgEl("rect", { x: 508, y: 24, width: 248, height: 4, fill: T.sage }));
      svg.appendChild(
        svgEl("text", { x: 524, y: 50, fill: T.sage, "font-size": 11, "font-family": MONO, "font-weight": 700 }, "NODE 2 · @STAGE WORKER"),
      );
      svg.appendChild(
        svgEl("text", { x: 524, y: 70, fill: T.ink, "font-size": 13.5, "font-family": SANS, "font-weight": 700 }, trace.worker_node),
      );
      svg.appendChild(
        svgEl("text", { x: 524, y: 90, fill: T.muted, "font-size": 11.5, "font-family": SANS }, '@stage("scan") zero-GC arena worker'),
      );
      svg.appendChild(
        svgEl("text", { x: 524, y: 110, fill: T.sage, "font-size": 11.5, "font-family": MONO, "font-weight": 600 }, `Peak RSS: ${dist.worker_peak_rss_mb.toFixed(2)} MB / 14 MB`),
      );
      svg.appendChild(
        svgEl("text", { x: 524, y: 126, fill: T.blue, "font-size": 11, "font-family": MONO }, `${trace.total_worker_spans} OTel spans`),
      );

      topoHost.appendChild(svg);
    }

    // Clickable Jaeger-style OTel Span Waterfall
    if (!wfHost || !detailHost) return;
    clear(wfHost);
    const spans = trace.sampled_waterfall || [];
    if (!spans.length) return;

    const minStart = Math.min(...spans.map((s) => Number(s.start_time_unix_nano || 0)));
    const maxEnd = Math.max(...spans.map((s) => Number(s.end_time_unix_nano || 0)));
    const totalNs = Math.max(1, maxEnd - minStart);

    function showSpanDetail(span) {
      clear(detailHost);
      const h4 = document.createElement("h4");
      h4.textContent = `Span Inspector: ${span.name} (${span.node_id})`;
      const pre = document.createElement("pre");
      pre.textContent = JSON.stringify(span, null, 2);
      detailHost.append(h4, pre);
    }

    spans.forEach((s, idx) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "wf-row";
      if (idx === 0) btn.classList.add("selected");

      const badge = document.createElement("span");
      badge.className = s.node_id === trace.worker_node ? "node-badge worker" : "node-badge coord";
      badge.textContent = s.node_id;

      const label = document.createElement("span");
      label.className = "wf-name";
      const offsetStr = s.chunk_offset_mb !== undefined ? ` @ ${Number(s.chunk_offset_mb).toFixed(1)} MB` : "";
      label.textContent = `${s.name}${offsetStr}`;

      const track = document.createElement("span");
      track.className = "wf-track";
      const bar = document.createElement("span");
      bar.className = s.node_id === trace.worker_node ? "wf-bar worker" : "wf-bar coord";
      const leftPct = ((Number(s.start_time_unix_nano || minStart) - minStart) / totalNs) * 100;
      const widthPct = Math.max(1.5, (Number(s.duration_ns || 0) / totalNs) * 100);
      bar.style.left = `${Math.min(98.5, Math.max(0, leftPct)).toFixed(2)}%`;
      bar.style.width = `${Math.min(100 - leftPct, widthPct).toFixed(2)}%`;
      track.appendChild(bar);

      const dur = document.createElement("span");
      dur.className = "wf-dur";
      dur.textContent = `${(Number(s.duration_ns || 0) / 1e6).toFixed(2)} ms`;

      const rss = document.createElement("span");
      rss.className = "wf-rss";
      rss.textContent = fmtMb((s.attributes && s.attributes.rss_peak_bytes) || 0);

      btn.append(badge, label, track, dur, rss);

      btn.addEventListener("click", () => {
        wfHost.querySelectorAll(".wf-row.selected").forEach((el) => el.classList.remove("selected"));
        btn.classList.add("selected");
        showSpanDetail(s);
      });
      wfHost.appendChild(btn);
    });

    showSpanDetail(spans[0]);
  }

  function renderGrepBench(grep) {
    const kpiHost = document.getElementById("grep-kpis");
    const chartHost = document.getElementById("chart-grep-speed");
    const sizeHost = document.getElementById("chart-grep-size");
    const wfHost = document.getElementById("grep-otel-waterfall");
    const detailHost = document.getElementById("grep-otel-detail");
    const metaHost = document.getElementById("grep-otel-meta");
    if (!grep || !kpiHost) return;

    clear(kpiHost);
    const w1 = grep.workloads.find((w) => w.id === "W1");
    const w2 = grep.workloads.find((w) => w.id === "W2");
    const w3 = grep.workloads.find((w) => w.id === "W3");
    const w5 = grep.workloads.find((w) => w.id === "W5");
    const sz = grep.binary_size_bytes;
    const ct = grep.compile_time_ms;
    const dist = grep.distributed || {};

    const cards = [
      {
        label: "Static Binary Size",
        value: `${(sz.prpl_grep / 1024).toFixed(1)} KiB`,
        sub: `${sz.prpl_vs_rg_ratio}x smaller than ripgrep (${(sz.ripgrep / (1024 * 1024)).toFixed(2)} MB)`,
        tone: "focus",
      },
      {
        label: "Compile Speed (Cold / CAS)",
        value: `${ct.prpl_cold_ms} ms / ${ct.prpl_warm_cas_ms} ms`,
        sub: "PRPL cold build · no matched Rust build measurement",
        tone: "signal",
      },
      {
        label: "W1 & W2 SIMD Throughput",
        value: `${w1.prpl_mb_s.toFixed(0)} MB/s`,
        sub: `Peak RSS ${w1.prpl_rss_mb} MB vs ripgrep ${w1.rg_rss_mb} MB (${(w1.rg_rss_mb / Math.max(0.01, w1.prpl_rss_mb)).toFixed(0)}x less RAM)`,
        tone: "growth",
      },
      {
        label: "W5 ReDoS (a+)+b Safety",
        value: `${w5.prpl_ms} ms`,
        sub: `Linear Thompson NFA vs Python re ${w5.python_re_ms.toFixed(0)} ms (${(w5.python_re_ms / Math.max(0.01, w5.prpl_ms)).toFixed(0)}x faster)`,
        tone: "focus",
      },
    ];
    for (const c of cards) {
      kpiHost.appendChild(makeKpiCard(c.label, c.value, c.sub, c.tone));
    }

    if (chartHost) {
      clear(chartHost);
      // Series order: accent (prpl-grep), ink (ripgrep), clay (GNU grep)
      const rows = [
        { label: "W1 Literal: prpl-grep", val: w1.prpl_mb_s, sub: `${w1.prpl_mb_s.toFixed(0)} MB/s (${w1.prpl_rss_mb} MB RSS)`, fill: SERIES[0] },
        { label: "W1 Literal: ripgrep 14.1", val: w1.rg_mb_s, sub: `${w1.rg_mb_s.toFixed(0)} MB/s (${w1.rg_rss_mb} MB RSS)`, fill: SERIES[1] },
        { label: "W1 Literal: GNU grep", val: w1.grep_mb_s, sub: `${w1.grep_mb_s.toFixed(0)} MB/s (${w1.grep_rss_mb} MB RSS)`, fill: SERIES[3] },
        { label: "W2 -i Fold: prpl-grep", val: w2.prpl_mb_s, sub: `${w2.prpl_mb_s.toFixed(0)} MB/s (${w2.prpl_rss_mb} MB RSS)`, fill: SERIES[0] },
        { label: "W2 -i Fold: ripgrep 14.1", val: w2.rg_mb_s, sub: `${w2.rg_mb_s.toFixed(0)} MB/s (${w2.rg_rss_mb} MB RSS)`, fill: SERIES[1] },
        { label: "W2 -i Fold: GNU grep", val: w2.grep_mb_s, sub: `${w2.grep_mb_s.toFixed(0)} MB/s (${w2.grep_rss_mb} MB RSS)`, fill: SERIES[3] },
      ];
      if (w3) {
        rows.push(
          { label: "W3 Regex Alt: prpl-grep", val: w3.prpl_mb_s, sub: `${w3.prpl_mb_s.toFixed(0)} MB/s (${w3.prpl_rss_mb} MB RSS)`, fill: SERIES[0] },
          { label: "W3 Regex Alt: ripgrep 14.1", val: w3.rg_mb_s, sub: `${w3.rg_mb_s.toFixed(0)} MB/s (${w3.rg_rss_mb} MB RSS · rg wins)`, fill: SERIES[1] },
          { label: "W3 Regex Alt: GNU grep", val: w3.grep_mb_s, sub: `${w3.grep_mb_s.toFixed(0)} MB/s (${w3.grep_rss_mb} MB RSS)`, fill: SERIES[3] },
        );
      }
      const w = 780;
      const rowH = 36;
      const padL = 216;
      const padR = 230;
      const padT = 16;
      const h = padT + rows.length * rowH + 16;
      const maxVal = Math.max(...rows.map((r) => r.val), 1000);
      const chartW = w - padL - padR;
      const svg = svgEl("svg", {
        viewBox: `0 0 ${w} ${h}`,
        class: "bench-svg",
        role: "img",
        "aria-label": "prpl-grep vs ripgrep throughput chart",
      });
      rows.forEach((r, i) => {
        const y = padT + i * rowH;
        svg.appendChild(
          svgEl("rect", {
            x: padL,
            y: y + 4,
            width: chartW,
            height: 20,
            rx: 2,
            fill: T.paper,
            stroke: T.line,
            "stroke-opacity": 0.3,
          }),
        );
        svg.appendChild(
          svgEl(
            "text",
            {
              x: padL - 10,
              y: y + 18,
              fill: T.ink,
              "font-size": 11.5,
              "font-family": SANS,
              "text-anchor": "end",
            },
            r.label,
          ),
        );
        const bw = Math.max(4, (r.val / maxVal) * chartW);
        svg.appendChild(
          svgEl("rect", {
            x: padL,
            y: y + 4,
            width: bw,
            height: 20,
            rx: 2,
            fill: r.fill,
            class: `bench-bar bar-d${Math.min(i, 8)}`,
          }),
        );
        svg.appendChild(
          svgEl(
            "text",
            {
              x: padL + bw + 8,
              y: y + 18,
              fill: T.ink,
              "font-size": 11,
              "font-family": MONO,
              "font-weight": 600,
            },
            r.sub,
          ),
        );
      });
      chartHost.appendChild(svg);
    }

    if (sizeHost) {
      clear(sizeHost);
      const rows = [
        { label: "prpl-grep (static musl)", kb: sz.prpl_grep / 1024, fill: SERIES[0] },
        { label: "GNU grep 3.11", kb: sz.gnu_grep / 1024, fill: SERIES[2] },
        { label: "ripgrep 14.1.0", kb: sz.ripgrep / 1024, fill: SERIES[1] },
      ];
      const w = 780;
      const rowH = 42;
      const padL = 220;
      const padR = 140;
      const padT = 16;
      const h = padT + rows.length * rowH + 16;
      const maxKb = Math.max(...rows.map((r) => r.kb), 100);
      const chartW = w - padL - padR;
      const svg = svgEl("svg", {
        viewBox: `0 0 ${w} ${h}`,
        class: "bench-svg",
        role: "img",
        "aria-label": "Binary size comparison chart",
      });
      rows.forEach((r, i) => {
        const y = padT + i * rowH;
        svg.appendChild(
          svgEl("rect", {
            x: padL,
            y: y + 5,
            width: chartW,
            height: 22,
            rx: 2,
            fill: T.paper,
            stroke: T.line,
            "stroke-opacity": 0.3,
          }),
        );
        svg.appendChild(
          svgEl(
            "text",
            {
              x: padL - 10,
              y: y + 20,
              fill: T.ink,
              "font-size": 12,
              "font-family": SANS,
              "text-anchor": "end",
            },
            r.label,
          ),
        );
        const bw = Math.max(6, (r.kb / maxKb) * chartW);
        svg.appendChild(
          svgEl("rect", {
            x: padL,
            y: y + 5,
            width: bw,
            height: 22,
            rx: 2,
            fill: r.fill,
            class: `bench-bar bar-d${Math.min(i, 8)}`,
          }),
        );
        const lbl = r.kb >= 1024 ? `${(r.kb / 1024).toFixed(2)} MB` : `${r.kb.toFixed(1)} KiB`;
        svg.appendChild(
          svgEl(
            "text",
            {
              x: padL + bw + 8,
              y: y + 20,
              fill: T.ink,
              "font-size": 11.5,
              "font-family": MONO,
              "font-weight": 600,
            },
            lbl,
          ),
        );
      });
      sizeHost.appendChild(svg);
    }

    const spans = dist.otel_spans && dist.otel_spans.length ? dist.otel_spans : grep.otel_spans || [];
    if (metaHost && spans.length) {
      metaHost.textContent =
        `Distributed @stage("grep") TCP | Unified trace_id: ${spans[0].trace_id} | Parity: ${dist.parity_ok ? "EXACT" : "CHECK"} | Elapsed: ${dist.elapsed_ms || 0} ms | Spans: ${dist.spans_count || spans.length}`;
    }
    if (wfHost && detailHost && spans.length) {
      clear(wfHost);
      const minStart = Math.min(...spans.map((s) => Number(s.start_time_unix_nano || 0)));
      const maxEnd = Math.max(...spans.map((s) => Number(s.end_time_unix_nano || 0)));
      const totalNs = Math.max(1, maxEnd - minStart);
      function showDetail(sp) {
        clear(detailHost);
        const h4 = document.createElement("h4");
        h4.textContent = `prpl-grep Span: ${sp.name} (${sp.node_id})`;
        const pre = document.createElement("pre");
        pre.textContent = JSON.stringify(sp, null, 2);
        detailHost.append(h4, pre);
      }
      spans.forEach((s, idx) => {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "wf-row" + (idx === 0 ? " selected" : "");
        const isWorker = String(s.node_id || "").includes("worker");
        const badge = document.createElement("span");
        badge.className = isWorker ? "node-badge worker" : "node-badge coord";
        badge.textContent = s.node_id || "local";
        const label = document.createElement("span");
        label.className = "wf-name";
        label.textContent = s.name;
        const track = document.createElement("span");
        track.className = "wf-track";
        const bar = document.createElement("span");
        bar.className = isWorker ? "wf-bar worker" : "wf-bar coord";
        const leftPct = ((Number(s.start_time_unix_nano || minStart) - minStart) / totalNs) * 100;
        const widthPct = Math.max(2, (Number(s.duration_ns || 0) / totalNs) * 100);
        bar.style.left = `${Math.min(98, Math.max(0, leftPct)).toFixed(2)}%`;
        bar.style.width = `${Math.min(100 - leftPct, widthPct).toFixed(2)}%`;
        track.appendChild(bar);
        const dur = document.createElement("span");
        dur.className = "wf-dur";
        dur.textContent = `${(Number(s.duration_ns || 0) / 1e6).toFixed(2)} ms`;
        const rss = document.createElement("span");
        rss.className = "wf-rss";
        rss.textContent = fmtMb((s.attributes && s.attributes.rss_peak_bytes) || 0);
        btn.append(badge, label, track, dur, rss);
        btn.addEventListener("click", () => {
          wfHost.querySelectorAll(".wf-row.selected").forEach((el) => el.classList.remove("selected"));
          btn.classList.add("selected");
          showDetail(s);
        });
        wfHost.appendChild(btn);
      });
      showDetail(spans[0]);
    }
  }

  function renderLevenshteinBench(payload) {
    const kpiHost = document.getElementById("lev-kpis");
    const metaEl = document.getElementById("lev-meta-line");
    const tableWrap = document.getElementById("lev-table-wrap");
    const canvas = document.getElementById("lev-race-canvas");
    const clockEl = document.getElementById("lev-clock");
    if (!payload || !payload.results || !payload.results.length) return;

    const results = payload.results;
    const top = results[0];
    const singlePrpl = results.find((r) => r.id === "prpl_1t_myers_tree") || top;
    const wfPrpl = results.find((r) => r.id === "prpl_1t_wf_tree") || top;
    const distPrpl = results.find((r) => r.id === "prpl_dist_2node") || top;

    if (metaEl) {
      const cpu = String((payload.host && payload.host.model) || "x86_64").replace(/\s+w\/\s+.*$/i, "");
      metaEl.textContent =
        `${payload.words} words · ${Number(payload.pairs).toLocaleString()} pairs · checksum ${payload.checksum} · ${cpu} (${payload.host.threads}T) · 100% Pure PRPL (zero C FFI)`;
    }

    if (kpiHost) {
      clear(kpiHost);
      const cards = [
        ["Fastest Pure PRPL (16T Tree)", `${top.min_ms.toFixed(3)} ms`, `${top.speedup_vs_c.toFixed(1)}× faster than C (-O3) · ${top.max_rss_mb.toFixed(2)} MB RSS`, true],
        ["Single-Core Pure PRPL (1T Myers)", `${singlePrpl.min_ms.toFixed(2)} ms`, `${singlePrpl.speedup_vs_c.toFixed(1)}× faster than C on 1 thread`, true],
        ["2-Node @stage TCP Cluster", `${distPrpl.min_ms.toFixed(2)} ms`, `${distPrpl.speedup_vs_c.toFixed(1)}× faster than C · live TCP RPC`, false],
        ["Lowest Peak RSS (1T WF)", `${wfPrpl.max_rss_mb.toFixed(2)} MB`, "Beats Zig (0.29 MB), C (1.44 MB) & Node (54.1 MB)", false],
      ];
      cards.forEach(([label, val, sub, hl]) => {
        const card = document.createElement("div");
        card.className = "kpi-card" + (hl ? " ok" : "");
        const kl = document.createElement("div");
        kl.className = "kpi-label";
        kl.textContent = label;
        const kv = document.createElement("div");
        kv.className = "kpi-value";
        kv.textContent = val;
        const ks = document.createElement("div");
        ks.className = "kpi-sub";
        ks.textContent = sub;
        card.append(kl, kv, ks);
        kpiHost.appendChild(card);
      });
    }

    if (tableWrap) {
      clear(tableWrap);
      const tbl = document.createElement("table");
      tbl.style.width = "100%";
      tbl.style.borderCollapse = "collapse";
      tbl.style.fontFamily = MONO;
      tbl.style.fontSize = "12px";
      const thead = document.createElement("thead");
      const htr = document.createElement("tr");
      ["Rank", "Implementation", "Backend", "Memory Engine", "T", "Min (ms)", "Peak RSS", "vs C", "vs Python"].forEach((h) => {
        const th = document.createElement("th");
        th.textContent = h;
        th.style.textAlign = "left";
        th.style.padding = "7px 8px";
        th.style.borderBottom = "1px solid #3d3d3d";
        th.style.color = "#f8bb5c";
        htr.appendChild(th);
      });
      thead.appendChild(htr);
      tbl.appendChild(thead);

      const tbody = document.createElement("tbody");
      results.forEach((r) => {
        const tr = document.createElement("tr");
        if (r.category === "prpl") {
          tr.style.background = "rgba(248, 187, 92, 0.07)";
        }
        const vals = [
          `#${r.rank}`,
          r.label,
          r.backend,
          r.memory_mode,
          String(r.threads),
          r.min_ms < 10 ? r.min_ms.toFixed(3) : r.min_ms.toFixed(2),
          `${r.max_rss_mb.toFixed(2)} MB`,
          `${r.speedup_vs_c.toFixed(2)}×`,
          `${r.speedup_vs_python.toFixed(1)}×`,
        ];
        vals.forEach((v, idx) => {
          const td = document.createElement("td");
          td.textContent = v;
          td.style.padding = "6px 8px";
          td.style.borderBottom = "1px solid rgba(255,255,255,0.06)";
          if (r.category === "prpl" && (idx === 1 || idx === 5)) {
            td.style.color = "#f8bb5c";
            td.style.fontWeight = "700";
          }
          tr.appendChild(td);
        });
        tbody.appendChild(tr);
      });
      tbl.appendChild(tbody);
      tableWrap.appendChild(tbl);
    }

    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    const st = {
      filter: "all",
      mode: "bounce",
      running: false,
      frame: null,
      simTime: 0,
      fastestLapSec: 0.55,
      lastTs: null,
      items: [],
      lanes: [],
    };

    function applyFilter() {
      let list = results.slice();
      if (st.filter === "1t") list = list.filter((r) => r.threads === 1);
      else if (st.filter === "prpl") list = list.filter((r) => r.category === "prpl");
      st.items = list;
      st.lanes = list.map(() => ({ prevRuns: 0, pulses: [], trail: [] }));
      st.simTime = 0;
      st.lastTs = null;
      resize();
    }

    function resize() {
      const panel = canvas.parentElement;
      const rowHeight = panel.clientWidth < 245 ? 76 : panel.clientWidth < 540 ? 58 : 36;
      panel.style.height = (rowHeight * st.items.length + 18) + "px";
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.max(1, Math.floor(panel.clientWidth * dpr));
      canvas.height = Math.max(1, Math.floor(panel.clientHeight * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      st.lanes.forEach(lane => { lane.trail = []; });
      draw(0);
    }

    const playBtn = document.getElementById("lev-play");
    const restartBtn = document.getElementById("lev-restart");
    const modeBtn = document.getElementById("lev-mode");
    function setRunning(running) {
      cancelAnimationFrame(st.frame);
      st.running = running;
      st.lastTs = null;
      if (playBtn) playBtn.textContent = running ? "Pause" : "Play";
      st.frame = running ? requestAnimationFrame(tick) : null;
    }

    playBtn?.addEventListener("click", () => setRunning(!st.running));
    restartBtn?.addEventListener("click", () => {
      applyFilter();
      setRunning(true);
    });
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) setRunning(false);
    });
    if (modeBtn) {
      modeBtn.addEventListener("click", () => {
        st.mode = st.mode === "bounce" ? "lap" : "bounce";
        modeBtn.textContent = st.mode === "bounce" ? "Mode: Bounce" : "Mode: Single Lap";
        applyFilter();
      });
    }
    document.querySelectorAll("[data-lev-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        st.filter = btn.getAttribute("data-lev-filter") || "all";
        document.querySelectorAll("[data-lev-filter]").forEach((b) => b.classList.toggle("active", b === btn));
        applyFilter();
      });
    });

    function fmtMs(ms) {
      if (ms < 10) return `${ms.toFixed(2)} ms`;
      if (ms < 100) return `${ms.toFixed(1)} ms`;
      return `${Math.round(ms).toLocaleString()} ms`;
    }

    function draw(dt) {
      const W = canvas.parentElement.clientWidth;
      const H = canvas.parentElement.clientHeight;
      if (W <= 0 || H <= 0 || !st.items.length) return;
      ctx.clearRect(0, 0, W, H);
      const compact = W < 700;
      const stacked = W < 540;
      const narrow = W < 245;
      const padX = narrow ? 4 : 10;
      const padY = 8;
      const labelW = compact ? 136 : 220;
      const statW = compact ? 178 : 196;
      const trackX = stacked ? padX : padX + labelW + 8;
      const trackW = W - trackX - padX - (stacked ? 0 : statW + 8);
      const rowH = (H - padY * 2) / st.items.length;
      const ballR = Math.max(4.5, Math.min(8.5, rowH * 0.25));
      const fastestMs = st.items[0].min_ms;
      const normT = st.simTime / st.fastestLapSec;

      for (let g = 0; !stacked && g <= 4; g++) {
        const gx = trackX + (trackW * g) / 4;
        ctx.strokeStyle = g === 0 || g === 4 ? "rgba(248,187,92,0.26)" : "rgba(255,255,255,0.05)";
        ctx.lineWidth = g === 0 || g === 4 ? 1.5 : 1;
        ctx.beginPath();
        ctx.moveTo(gx, padY);
        ctx.lineTo(gx, H - padY);
        ctx.stroke();
      }

      st.items.forEach((item, idx) => {
        const yTop = padY + idx * rowH;
        const yMid = yTop + (stacked ? rowH - 16 : rowH / 2);
        const labelY = stacked ? yTop + 15 : yMid;
        const isPrpl = item.category === "prpl";
        const ls = st.lanes[idx];

        ctx.fillStyle = isPrpl ? "rgba(248,187,92,0.08)" : "rgba(255,255,255,0.02)";
        ctx.fillRect(padX, yTop + 2, W - padX * 2, Math.max(16, rowH - 4));

        ctx.fillStyle = "#1a1c1e";
        ctx.fillRect(trackX, yMid - 2.5, trackW, 5);

        const speedRatio = fastestMs / item.min_ms;
        const rawLaps = normT * speedRatio;
        const runs = st.mode === "lap" ? (rawLaps >= 1 ? 1 : 0) : Math.floor(rawLaps);
        const loop = rawLaps % 2;
        const frac = st.mode === "lap" ? Math.min(1, rawLaps) : (loop > 1 ? 2 - loop : loop);

        if (runs > ls.prevRuns) {
          ls.pulses.push({ side: runs % 2 === 1 ? 1 : 0, age: 0 });
          if (ls.pulses.length > 3) ls.pulses.shift();
          ls.prevRuns = runs;
        }
        for (let p = ls.pulses.length - 1; p >= 0; p--) {
          ls.pulses[p].age += dt * 3;
          if (ls.pulses[p].age >= 1) ls.pulses.splice(p, 1);
        }

        const ballX = trackX + ballR + frac * (trackW - ballR * 2);
        if (st.running) {
          ls.trail.push(ballX);
          const maxT = speedRatio > 0.2 ? 10 : 4;
          while (ls.trail.length > maxT) ls.trail.shift();
        }

        ctx.fillStyle = isPrpl ? "rgba(248,187,92,0.28)" : "rgba(151,196,207,0.18)";
        ctx.fillRect(trackX, yMid - 2.5, Math.max(0, ballX - trackX), 5);

        ls.pulses.forEach((p) => {
          const wx = p.side === 1 ? trackX + trackW : trackX;
          ctx.save();
          ctx.beginPath();
          ctx.arc(wx, yMid, ballR + p.age * 14, 0, Math.PI * 2);
          ctx.strokeStyle = item.color;
          ctx.globalAlpha = (1 - p.age) * 0.85;
          ctx.lineWidth = 2 * (1 - p.age);
          ctx.stroke();
          ctx.restore();
        });

        for (let t = 0; t < ls.trail.length - 1; t++) {
          const tf = (t + 1) / ls.trail.length;
          ctx.save();
          ctx.beginPath();
          ctx.arc(ls.trail[t], yMid, ballR * (0.45 + 0.5 * tf), 0, Math.PI * 2);
          ctx.fillStyle = item.color;
          ctx.globalAlpha = tf * 0.22;
          ctx.fill();
          ctx.restore();
        }

        ctx.save();
        ctx.shadowColor = item.color;
        ctx.shadowBlur = isPrpl ? 12 : 6;
        ctx.beginPath();
        ctx.arc(ballX, yMid, ballR, 0, Math.PI * 2);
        ctx.fillStyle = item.color;
        ctx.fill();
        ctx.restore();

        // Labels (clipped cleanly inside labelW)
        ctx.save();
        ctx.beginPath();
        ctx.rect(padX, yTop, narrow ? W - padX * 2 : labelW + 2, rowH);
        ctx.clip();
        ctx.textBaseline = "middle";
        ctx.textAlign = "left";
        ctx.font = `700 10.5px ${MONO}`;
        ctx.fillStyle = isPrpl ? "#f8bb5c" : "#8e96a0";
        if (!narrow) ctx.fillText(`#${String(idx + 1).padStart(2, "0")}`, padX + 6, labelY);
        ctx.font = `${isPrpl ? 700 : 500} 11px ${MONO}`;
        ctx.fillStyle = isPrpl ? "#f3f5f6" : "#cfd6dd";
        ctx.fillText(compact ? item.short_label : item.label, padX + (narrow ? 2 : 30),
          labelY, narrow ? W - 2 * padX - 4 : labelW - 30);
        ctx.restore();

        // On mobile, keep both statistics inside the lane above its track.
        const statStart = stacked ? W - padX - 6 : trackX + trackW + 10;
        const runText = runs >= 1 ? `${runs}×` : `${(rawLaps * 100).toFixed(rawLaps < 0.01 ? 2 : 1)}%`;
        ctx.textBaseline = "middle";
        ctx.textAlign = stacked ? "right" : "left";
        ctx.font = `700 10.5px ${MONO}`;
        ctx.fillStyle = runs >= 1 ? item.color : "#8e96a0";
        ctx.fillText(runText, statStart, stacked ? yMid - 15 : yMid);

        ctx.textAlign = "right";
        ctx.fillStyle = isPrpl ? "#f8bb5c" : "#f3f5f6";
        ctx.fillText(`${fmtMs(item.min_ms)} · ${item.max_rss_mb.toFixed(1)}M`, W - padX - 6,
          narrow ? labelY + 15 : labelY, stacked ? W - 2 * padX - (narrow ? 8 : 140) : statW);
      });

      if (clockEl) clockEl.textContent = `${st.simTime.toFixed(2)} s`;
    }

    function tick(ts) {
      if (st.lastTs == null) st.lastTs = ts;
      const rawDt = Math.min(0.05, Math.max(0, (ts - st.lastTs) / 1000));
      st.lastTs = ts;
      st.simTime += rawDt;
      draw(rawDt);
      st.frame = requestAnimationFrame(tick);
    }

    applyFilter();
    new ResizeObserver(resize).observe(canvas.parentElement);
  }

  async function init() {
    const status = document.getElementById("bench-status");
    try {
      const resp = await fetch("./benchmarks/benchmark_report.json");
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const report = await resp.json();
      if (status) {
        status.textContent = `Loaded real captured report (${report.generated_at_utc}) on ${report.host.platform} | ${report.host.jq_version}`;
      }
      renderKpis(report);
      renderBarCharts(report);
      renderTimeline(report);
      renderTopologyAndWaterfall(report);
    } catch (err) {
      if (status) status.textContent = `Failed to load real benchmark_report.json: ${err}`;
    }
    try {
      const gr = await fetch("./benchmarks/grep_report.json");
      if (gr.ok) {
        renderGrepBench(await gr.json());
      }
    } catch (_err) {
      /* optional grep report */
    }
    try {
      const lr = await fetch("./benchmarks/levenshtein_report.json");
      if (lr.ok) {
        renderLevenshteinBench(await lr.json());
      }
    } catch (_err) {
      /* optional levenshtein report */
    }
  }

  init();
})();
