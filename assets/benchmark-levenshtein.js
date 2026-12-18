import { T, MONO, clear } from "./benchmark-chart.js";

export function renderLevenshteinBench(payload) {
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

  function drawRaceGrid(stacked, trackX, trackW, H, padY) {
    for (let g = 0; !stacked && g <= 4; g++) {
      const gx = trackX + (trackW * g) / 4;
      ctx.strokeStyle = g === 0 || g === 4 ? "rgba(248,187,92,0.26)" : "rgba(255,255,255,0.05)";
      ctx.lineWidth = g === 0 || g === 4 ? 1.5 : 1;
      ctx.beginPath();
      ctx.moveTo(gx, padY);
      ctx.lineTo(gx, H - padY);
      ctx.stroke();
    }
  }

  function advanceLane(item, ls, fastestMs, normT, dt, trackX, trackW, ballR) {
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
    return {ballX, runs, rawLaps};
  }

  function drawLaneLabel(item, idx, layout, yTop, labelY) {
    const {W, padX, labelW, rowH, compact, narrow} = layout;
    const isPrpl = item.category === "prpl";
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
  }

  function drawLaneStats(item, layout, labelY, yMid, runs, rawLaps) {
    const {W, padX, trackX, trackW, narrow, stacked, statW} = layout;
    const isPrpl = item.category === "prpl";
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

    drawRaceGrid(stacked, trackX, trackW, H, padY);

    const layout = {W, padX, labelW, rowH, compact, narrow, stacked, statW, trackX, trackW};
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

      const {ballX, runs, rawLaps} = advanceLane(item, ls, fastestMs, normT, dt, trackX, trackW, ballR);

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

      drawLaneLabel(item, idx, layout, yTop, labelY);
      drawLaneStats(item, layout, labelY, yMid, runs, rawLaps);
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
