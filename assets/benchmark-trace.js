import { T, SERIES, MONO, SANS, svgEl, clear, fmtMb } from "./benchmark-chart.js";

export function renderTimeline(report) {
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

  function drawChartGrid() {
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
  }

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

    drawChartGrid();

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

export function renderTopologyAndWaterfall(report) {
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
