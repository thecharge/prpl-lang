// Interactive 1.00 GiB Benchmark & OpenTelemetry Trace Explorer (`Task 18.4`).
// Driven exclusively by real captured JSON at `./benchmarks/benchmark_report.json` (zero mocked numbers).
(function () {
  "use strict";

  const SVG_NS = "http://www.w3.org/2000/svg";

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
        label: "Dataset Size (Verified Parity)",
        value: `${report.dataset.size_mb.toFixed(0)} MiB`,
        sub: `${report.dataset.lines.toLocaleString()} NDJSON lines | ${report.dataset.matches ?? report.dataset.expected_matches} matches`,
      },
      {
        label: "PRPL Local (14 MB Cap)",
        value: `${local.peak_rss_mb.toFixed(2)} MB RSS`,
        sub: `${local.throughput_mb_s.toFixed(1)} MB/s (${(local.throughput_mb_s / jqNdjson.throughput_mb_s).toFixed(1)}x vs jq NDJSON)`,
      },
      {
        label: "PRPL 2-Container @stage TCP",
        value: `${dist.peak_rss_mb.toFixed(2)} MB max/node`,
        sub: `Coord ${dist.coord_peak_rss_mb.toFixed(2)} MB | Worker ${dist.worker_peak_rss_mb.toFixed(2)} MB | ${dist.throughput_mb_s.toFixed(1)} MB/s`,
      },
      {
        label: "jq -s DOM Slurp (14 MB Cap)",
        value: jqDom.oom_killed ? "OOM-KILLED (137)" : `${jqDom.peak_rss_mb} MB`,
        sub: `SIGKILL in ${jqDom.wall_ms} ms under --memory=14m`,
      },
    ];

    for (const c of cards) {
      const box = document.createElement("div");
      box.className = "kpi-card";
      const lbl = document.createElement("div");
      lbl.className = "kpi-label";
      lbl.textContent = c.label;
      const val = document.createElement("div");
      val.className = "kpi-value";
      val.textContent = c.value;
      const sub = document.createElement("div");
      sub.className = "kpi-sub";
      sub.textContent = c.sub;
      box.appendChild(lbl);
      box.appendChild(val);
      box.appendChild(sub);
      grid.appendChild(box);
    }
  }

  function renderBarCharts(report) {
    // 1. Peak RSS Chart with 14 MB red dashed ceiling
    const rssHost = document.getElementById("chart-rss");
    if (rssHost) {
      clear(rssHost);
      const runs = report.runs;
      const w = 780;
      const rowH = 44;
      const padL = 260;
      const padR = 95;
      const padT = 26;
      const h = padT + runs.length * rowH + 34;
      const maxMb = 16.0;
      const chartW = w - padL - padR;

      const svg = svgEl("svg", { viewBox: `0 0 ${w} ${h}`, class: "bench-svg", role: "img", "aria-label": "Peak RSS comparison chart" });
      // 14 MB limit threshold line
      const limitX = padL + (14.0 / maxMb) * chartW;
      svg.appendChild(svgEl("line", { x1: limitX, y1: padT - 12, x2: limitX, y2: h - 22, stroke: "#ff6b81", "stroke-width": 2, "stroke-dasharray": "6 4" }));
      svg.appendChild(svgEl("text", { x: limitX - 4, y: 14, fill: "#ff6b81", "font-size": 11, "text-anchor": "end", "font-weight": 700 }, "14.0 MB Hard Cap"));

      runs.forEach((r, i) => {
        const y = padT + i * rowH;
        svg.appendChild(svgEl("text", { x: padL - 10, y: y + 20, fill: "#e6e9f2", "font-size": 12, "text-anchor": "end" }, r.label));
        const val = Number(r.peak_rss_mb || 0);
        const bw = Math.max(4, (Math.min(maxMb, val) / maxMb) * chartW);
        const fill = r.oom_killed ? "#ff6b81" : r.engine === "prpl" ? "#38d9a9" : "#82aaff";
        svg.appendChild(svgEl("rect", { x: padL, y: y + 6, width: bw, height: 22, rx: 4, fill }));
        const lbl = r.oom_killed ? "OOM (exit 137)" : `${val.toFixed(2)} MB`;
        svg.appendChild(svgEl("text", { x: padL + bw + 8, y: y + 21, fill: r.oom_killed ? "#ff6b81" : "#e6e9f2", "font-size": 12, "font-weight": 600 }, lbl));
      });
      rssHost.appendChild(svg);
    }

    // 2. Throughput (MB/s) Chart
    const tpHost = document.getElementById("chart-throughput");
    if (tpHost) {
      clear(tpHost);
      const runs = report.runs;
      const w = 780;
      const rowH = 44;
      const padL = 260;
      const padR = 110;
      const padT = 20;
      const h = padT + runs.length * rowH + 24;
      const maxTp = Math.max(...runs.map((r) => Number(r.throughput_mb_s || 0)), 400);
      const chartW = w - padL - padR;

      const svg = svgEl("svg", { viewBox: `0 0 ${w} ${h}`, class: "bench-svg", role: "img", "aria-label": "Throughput MB/s comparison chart" });
      runs.forEach((r, i) => {
        const y = padT + i * rowH;
        svg.appendChild(svgEl("text", { x: padL - 10, y: y + 20, fill: "#e6e9f2", "font-size": 12, "text-anchor": "end" }, r.label));
        const tp = Number(r.throughput_mb_s || 0);
        const bw = Math.max(4, (tp / maxTp) * chartW);
        const fill = r.oom_killed ? "#ff6b81" : r.engine === "prpl" ? "#c792ea" : "#82aaff";
        svg.appendChild(svgEl("rect", { x: padL, y: y + 6, width: bw, height: 22, rx: 4, fill }));
        const lbl = r.oom_killed ? "0 MB/s (OOM)" : `${tp.toFixed(1)} MB/s`;
        svg.appendChild(svgEl("text", { x: padL + bw + 8, y: y + 21, fill: "#e6e9f2", "font-size": 12, "font-weight": 600 }, lbl));
      });
      tpHost.appendChild(svg);
    }
  }

  function renderTimeline(report) {
    const host = document.getElementById("chart-timeline");
    const slider = document.getElementById("timeline-slider");
    const hud = document.getElementById("timeline-hud");
    const playBtn = document.getElementById("timeline-play");
    if (!host || !slider || !hud) return;

    const local = report.runs.find((r) => r.id === "prpl_local_14m");
    const dist = report.runs.find((r) => r.id === "prpl_distributed_2c_14m");
    const ptsLocal = (local && local.watermarks) || [];
    const ptsDist = (dist && dist.watermarks) || [];
    const count = Math.max(ptsLocal.length, ptsDist.length);
    if (!count) return;

    slider.max = String(count - 1);
    slider.value = String(count - 1);

    const w = 780;
    const h = 230;
    const padL = 58;
    const padR = 24;
    const padT = 22;
    const padB = 34;
    const cw = w - padL - padR;
    const ch = h - padT - padB;
    const maxMb = 1024;
    const maxRss = 16.0;

    const xOf = (mb) => padL + (mb / maxMb) * cw;
    const yOf = (rssMb) => padT + ch - (rssMb / maxRss) * ch;

    clear(host);
    const svg = svgEl("svg", { viewBox: `0 0 ${w} ${h}`, class: "bench-svg", role: "img", "aria-label": "Memory watermark timeline from 0 to 1024 MB" });

    // Grid & axes
    for (const tick of [0, 4, 8, 12, 14]) {
      const y = yOf(tick);
      svg.appendChild(svgEl("line", { x1: padL, y1: y, x2: w - padR, y2: y, stroke: tick === 14 ? "#ff6b81" : "#2a2f45", "stroke-dasharray": tick === 14 ? "6 4" : "2 4" }));
      svg.appendChild(svgEl("text", { x: padL - 8, y: y + 4, fill: tick === 14 ? "#ff6b81" : "#9aa3bd", "font-size": 11, "text-anchor": "end" }, `${tick} MB`));
    }
    for (const mbTick of [0, 256, 512, 768, 1024]) {
      const x = xOf(mbTick);
      svg.appendChild(svgEl("text", { x, y: h - 10, fill: "#9aa3bd", "font-size": 11, "text-anchor": "middle" }, `${mbTick} MB`));
    }

    const toPoints = (pts) =>
      pts
        .map((p) => {
          const rssMb = Number(p.rss_bytes || p.worker_rss_bytes || p.coord_rss_bytes || 0) / (1024 * 1024);
          return `${xOf(Number(p.mb_processed || 0)).toFixed(1)},${yOf(rssMb).toFixed(1)}`;
        })
        .join(" ");

    if (ptsLocal.length) {
      svg.appendChild(svgEl("polyline", { points: toPoints(ptsLocal), fill: "none", stroke: "#38d9a9", "stroke-width": 2.6 }));
    }
    if (ptsDist.length) {
      svg.appendChild(svgEl("polyline", { points: toPoints(ptsDist), fill: "none", stroke: "#c792ea", "stroke-width": 2.4, "stroke-dasharray": "5 3" }));
    }

    const cursorLine = svgEl("line", { x1: padL, y1: padT, x2: padL, y2: padT + ch, stroke: "#ffcb6b", "stroke-width": 1.8 });
    const dotLocal = svgEl("circle", { cx: padL, cy: yOf(1), r: 5, fill: "#38d9a9" });
    const dotDist = svgEl("circle", { cx: padL, cy: yOf(1), r: 5, fill: "#c792ea" });
    svg.appendChild(cursorLine);
    svg.appendChild(dotLocal);
    svg.appendChild(dotDist);
    host.appendChild(svg);

    function updateScrub(idx) {
      const i = Math.max(0, Math.min(count - 1, Number(idx)));
      const pl = ptsLocal[Math.min(i, ptsLocal.length - 1)] || { mb_processed: 0, rss_bytes: 0, matches_so_far: 0 };
      const pd = ptsDist[Math.min(i, ptsDist.length - 1)] || pl;
      const mb = Number(pl.mb_processed || 0);
      const localMb = Number(pl.rss_bytes || 0) / (1024 * 1024);
      const distMb = Number(pd.rss_bytes || pd.worker_rss_bytes || 0) / (1024 * 1024);
      const cx = xOf(mb);
      cursorLine.setAttribute("x1", cx.toFixed(1));
      cursorLine.setAttribute("x2", cx.toFixed(1));
      dotLocal.setAttribute("cx", cx.toFixed(1));
      dotLocal.setAttribute("cy", yOf(localMb).toFixed(1));
      dotDist.setAttribute("cx", cx.toFixed(1));
      dotDist.setAttribute("cy", yOf(distMb).toFixed(1));
      hud.textContent =
        `Processed: ${mb} / 1,024 MB | PRPL Local RSS: ${localMb.toFixed(2)} MB | PRPL 2-Container RSS: ${distMb.toFixed(2)} MB | Matches: ${Number(pl.matches_so_far || 0).toLocaleString()} | Headroom below 14 MB cap: ${(14.0 - Math.max(localMb, distMb)).toFixed(2)} MB`;
    }

    slider.addEventListener("input", () => updateScrub(slider.value));
    updateScrub(count - 1);

    let timer = null;
    if (playBtn) {
      playBtn.addEventListener("click", () => {
        if (timer) {
          clearInterval(timer);
          timer = null;
          playBtn.textContent = "Play Timeline";
          return;
        }
        let cur = 0;
        slider.value = "0";
        updateScrub(0);
        playBtn.textContent = "Pause";
        timer = setInterval(() => {
          cur += 1;
          if (cur >= count) {
            clearInterval(timer);
            timer = null;
            playBtn.textContent = "Play Timeline";
            return;
          }
          slider.value = String(cur);
          updateScrub(cur);
        }, 140);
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
        `Unified W3C trace_id: ${trace.unified_trace_id} | Transport: ${trace.transport.toUpperCase()} | Chunk size: ${(trace.chunk_bytes / 1024).toFixed(0)} KiB | Total captured spans: ${(trace.total_coord_spans + trace.total_worker_spans).toLocaleString()} (${trace.total_coord_spans} coord + ${trace.total_worker_spans} worker)`;
    }

    // Animated 2-Container Execution Topology SVG
    if (topoHost) {
      clear(topoHost);
      const svg = svgEl("svg", { viewBox: "0 0 780 150", class: "bench-svg", role: "img", "aria-label": "2-container PRPL execution topology" });
      // Coordinator box
      svg.appendChild(svgEl("rect", { x: 24, y: 24, width: 250, height: 102, rx: 10, fill: "#1c2030", stroke: "#c792ea", "stroke-width": 2 }));
      svg.appendChild(svgEl("text", { x: 40, y: 50, fill: "#e4c8ff", "font-size": 14, "font-weight": 700 }, `Container 1: ${trace.coord_node}`));
      svg.appendChild(svgEl("text", { x: 40, y: 74, fill: "#9aa3bd", "font-size": 12 }, "Streams 256 KiB chunks + merges"));
      svg.appendChild(svgEl("text", { x: 40, y: 96, fill: "#38d9a9", "font-size": 12, "font-weight": 600 }, `Peak RSS: ${dist.coord_peak_rss_mb.toFixed(2)} MB / 14 MB cap`));
      svg.appendChild(svgEl("text", { x: 40, y: 114, fill: "#89ddff", "font-size": 11 }, `${trace.total_coord_spans} OTel spans`));

      // Link arrows
      svg.appendChild(svgEl("line", { x1: 274, y1: 62, x2: 506, y2: 62, stroke: "#89ddff", "stroke-width": 2.2 }));
      svg.appendChild(svgEl("line", { x1: 506, y1: 92, x2: 274, y2: 92, stroke: "#38d9a9", "stroke-width": 2.2 }));
      svg.appendChild(svgEl("text", { x: 390, y: 52, fill: "#89ddff", "font-size": 11, "text-anchor": "middle" }, "W3C traceparent + 256 KiB chunk →"));
      svg.appendChild(svgEl("text", { x: 390, y: 110, fill: "#38d9a9", "font-size": 11, "text-anchor": "middle" }, "← partial counts + OTLP spans"));

      const pkt = svgEl("circle", { cx: 290, cy: 62, r: 5, fill: "#ffcb6b" });
      const anim = svgEl("animate", { attributeName: "cx", values: "284;496;284", dur: "2.4s", repeatCount: "indefinite" });
      pkt.appendChild(anim);
      svg.appendChild(pkt);

      // Worker box
      svg.appendChild(svgEl("rect", { x: 506, y: 24, width: 250, height: 102, rx: 10, fill: "#1c2030", stroke: "#38d9a9", "stroke-width": 2 }));
      svg.appendChild(svgEl("text", { x: 522, y: 50, fill: "#38d9a9", "font-size": 14, "font-weight": 700 }, `Container 2: ${trace.worker_node}`));
      svg.appendChild(svgEl("text", { x: 522, y: 74, fill: "#9aa3bd", "font-size": 12 }, "@stage(\"scan\") zero-GC arena worker"));
      svg.appendChild(svgEl("text", { x: 522, y: 96, fill: "#38d9a9", "font-size": 12, "font-weight": 600 }, `Peak RSS: ${dist.worker_peak_rss_mb.toFixed(2)} MB / 14 MB cap`));
      svg.appendChild(svgEl("text", { x: 522, y: 114, fill: "#89ddff", "font-size": 11 }, `${trace.total_worker_spans} OTel spans`));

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
      detailHost.appendChild(h4);
      detailHost.appendChild(pre);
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

      btn.appendChild(badge);
      btn.appendChild(label);
      btn.appendChild(track);
      btn.appendChild(dur);
      btn.appendChild(rss);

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
    const w5 = grep.workloads.find((w) => w.id === "W5");
    const sz = grep.binary_size_bytes;
    const ct = grep.compile_time_ms;
    const dist = grep.distributed || {};

    const cards = [
      {
        label: "Static Binary Size",
        value: `${(sz.prpl_grep / 1024).toFixed(1)} KiB`,
        sub: `${sz.prpl_vs_rg_ratio}x smaller than ripgrep (${(sz.ripgrep / (1024 * 1024)).toFixed(2)} MB)`,
      },
      {
        label: "Compile Speed (Cold / CAS)",
        value: `${ct.prpl_cold_ms} ms / ${ct.prpl_warm_cas_ms} ms`,
        sub: `${(ct.rg_reference_rust_release_ms / Math.max(1, ct.prpl_cold_ms)).toFixed(1)}x faster cold than Rust release build`,
      },
      {
        label: "W1 & W2 SIMD Throughput",
        value: `${w1.prpl_mb_s.toFixed(0)} MB/s`,
        sub: `Peak RSS ${w1.prpl_rss_mb} MB vs ripgrep ${w1.rg_rss_mb} MB (${(w1.rg_rss_mb / Math.max(0.01, w1.prpl_rss_mb)).toFixed(0)}x less RAM)`,
      },
      {
        label: "W5 ReDoS (a+)+b Safety",
        value: `${w5.prpl_ms} ms`,
        sub: `Linear Thompson NFA vs Python re ${w5.python_re_ms.toFixed(0)} ms (${(w5.python_re_ms / Math.max(0.01, w5.prpl_ms)).toFixed(0)}x faster)`,
      },
    ];
    for (const c of cards) {
      const box = document.createElement("div");
      box.className = "kpi-card";
      box.innerHTML = `<div class="kpi-label"></div><div class="kpi-value"></div><div class="kpi-sub"></div>`;
      box.children[0].textContent = c.label;
      box.children[1].textContent = c.value;
      box.children[2].textContent = c.sub;
      kpiHost.appendChild(box);
    }

    if (chartHost) {
      clear(chartHost);
      const rows = [
        { label: "W1 Literal: prpl-grep", val: w1.prpl_mb_s, sub: `${w1.prpl_mb_s.toFixed(0)} MB/s (${w1.prpl_rss_mb} MB RSS)`, fill: "#38d9a9" },
        { label: "W1 Literal: ripgrep 14.1", val: w1.rg_mb_s, sub: `${w1.rg_mb_s.toFixed(0)} MB/s (${w1.rg_rss_mb} MB RSS)`, fill: "#82aaff" },
        { label: "W1 Literal: GNU grep", val: w1.grep_mb_s, sub: `${w1.grep_mb_s.toFixed(0)} MB/s (${w1.grep_rss_mb} MB RSS)`, fill: "#697098" },
        { label: "W2 -i Fold: prpl-grep", val: w2.prpl_mb_s, sub: `${w2.prpl_mb_s.toFixed(0)} MB/s (${w2.prpl_rss_mb} MB RSS)`, fill: "#38d9a9" },
        { label: "W2 -i Fold: ripgrep 14.1", val: w2.rg_mb_s, sub: `${w2.rg_mb_s.toFixed(0)} MB/s (${w2.rg_rss_mb} MB RSS)`, fill: "#82aaff" },
        { label: "W2 -i Fold: GNU grep", val: w2.grep_mb_s, sub: `${w2.grep_mb_s.toFixed(0)} MB/s (${w2.grep_rss_mb} MB RSS)`, fill: "#697098" },
      ];
      const w = 780, rowH = 38, padL = 220, padR = 200, padT = 18;
      const h = padT + rows.length * rowH + 16;
      const maxVal = Math.max(...rows.map((r) => r.val), 1000);
      const chartW = w - padL - padR;
      const svg = svgEl("svg", { viewBox: `0 0 ${w} ${h}`, class: "bench-svg", role: "img", "aria-label": "prpl-grep vs ripgrep throughput chart" });
      rows.forEach((r, i) => {
        const y = padT + i * rowH;
        svg.appendChild(svgEl("text", { x: padL - 10, y: y + 18, fill: "#e6e9f2", "font-size": 12, "text-anchor": "end" }, r.label));
        const bw = Math.max(4, (r.val / maxVal) * chartW);
        svg.appendChild(svgEl("rect", { x: padL, y: y + 4, width: bw, height: 20, rx: 4, fill: r.fill }));
        svg.appendChild(svgEl("text", { x: padL + bw + 8, y: y + 18, fill: "#e6e9f2", "font-size": 11.5, "font-weight": 600 }, r.sub));
      });
      chartHost.appendChild(svg);
    }

    if (sizeHost) {
      clear(sizeHost);
      const rows = [
        { label: "prpl-grep (static musl)", kb: sz.prpl_grep / 1024, fill: "#38d9a9" },
        { label: "GNU grep 3.11", kb: sz.gnu_grep / 1024, fill: "#c792ea" },
        { label: "ripgrep 14.1.0", kb: sz.ripgrep / 1024, fill: "#82aaff" },
      ];
      const w = 780, rowH = 40, padL = 220, padR = 140, padT = 16;
      const h = padT + rows.length * rowH + 16;
      const maxKb = Math.max(...rows.map((r) => r.kb), 100);
      const chartW = w - padL - padR;
      const svg = svgEl("svg", { viewBox: `0 0 ${w} ${h}`, class: "bench-svg", role: "img", "aria-label": "Binary size comparison chart" });
      rows.forEach((r, i) => {
        const y = padT + i * rowH;
        svg.appendChild(svgEl("text", { x: padL - 10, y: y + 19, fill: "#e6e9f2", "font-size": 12, "text-anchor": "end" }, r.label));
        const bw = Math.max(6, (r.kb / maxKb) * chartW);
        svg.appendChild(svgEl("rect", { x: padL, y: y + 5, width: bw, height: 20, rx: 4, fill: r.fill }));
        const lbl = r.kb >= 1024 ? `${(r.kb / 1024).toFixed(2)} MB` : `${r.kb.toFixed(1)} KiB`;
        svg.appendChild(svgEl("text", { x: padL + bw + 8, y: y + 19, fill: "#e6e9f2", "font-size": 12, "font-weight": 600 }, lbl));
      });
      sizeHost.appendChild(svg);
    }

    const spans = (dist.otel_spans && dist.otel_spans.length) ? dist.otel_spans : (grep.otel_spans || []);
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
        detailHost.appendChild(h4);
        detailHost.appendChild(pre);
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
  }

  init();
})();
