import { T, SERIES, MONO, SANS, svgEl, clear, fmtMb, makeKpiCard } from "./benchmark-chart.js";

export function renderGrepBench(grep) {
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

  renderGrepWaterfall(grep, dist, metaHost, wfHost, detailHost);
}

function renderGrepWaterfall(grep, dist, metaHost, wfHost, detailHost) {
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
