/* sndv.xyz motion-data choreography: axis first, bars+numbers second, focus marker last. */

const REDUCED = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const LOWER_BETTER_UNITS = new Set(["ms", "µs", "s", "MiB", "KiB", "KiB RSS", "KiB bin", "pages"]);

function formatVal(v, decimals, unit) {
  const txt = decimals > 0
    ? v.toFixed(decimals)
    : Math.round(v).toLocaleString("en-US");
  return unit ? `${txt} ${unit}` : txt;
}

function directionLabel(unit) {
  if (LOWER_BETTER_UNITS.has(unit)) return "Lower is better";
  return "Higher is better";
}

function parseSlowDurationMs() {
  const raw = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--duration-slow"));
  return Number.isFinite(raw) && raw > 0 ? raw : 420;
}

function buildBarRow(bar, maxVal, count, instant) {
  const row = document.createElement("div");
  row.className = "story-bar-row";
  row.dataset.focus = bar.focus ? "true" : "false";

  const label = document.createElement("span");
  label.className = "story-bar-label";
  label.textContent = bar.label;

  const track = document.createElement("div");
  track.className = "story-bar-track";
  const fill = document.createElement("div");
  fill.className = "story-bar-fill";
  track.appendChild(fill);

  const num = document.createElement("span");
  num.className = "story-bar-num";
  num.textContent = formatVal(instant ? bar.value : 0, bar.decimals || 0, bar.unit || "");

  if (count > 1) row.append(label, track, num);
  else {
    row.classList.add("single-reading");
    row.append(label, num);
  }
  return { row, bar, fill, num, pct: maxVal ? (100 * bar.value) / maxVal : 0 };
}

const HASH_TO_SUITE = {
  "vector-search": "vector_db",
  "vector-comparison": "vector_db",
  "alpha8-comparison": "vector_db",
  "dossier-vector": "vector_db",
  "gateway-api": "gateway",
  "prpl-lsd-benchmarks": "prpl_lsd",
  "dossier-prpl-lsd": "prpl_lsd",
  "suite-ledger": "finance_ledger",
  "ledger-scale": "finance_ledger",
  "suite-math": "classical_mechanics",
  "scalar-math": "classical_mechanics",
  "suite-terminal": "design_tokens_tui",
  "agent-terminal": "design_tokens_tui",
};

function suiteIdFromHash(hash, suites) {
  if (!hash || hash.length < 2) return null;
  let raw = "";
  try {
    raw = decodeURIComponent(hash.slice(1)).trim();
  } catch {
    raw = hash.slice(1).trim();
  }
  if (!raw) return null;
  if (HASH_TO_SUITE[raw]) return HASH_TO_SUITE[raw];
  const stripped = raw.replace(/^(?:story-tab-|suite-)/, "");
  const normalized = stripped.replace(/-/g, "_");
  const match = suites.find(
    (s) => s.id === raw || s.id === stripped || s.id === normalized
  );
  return match ? match.id : null;
}

function revealBarsIn(root) {
  if (!root) return;
  for (const bar of root.querySelectorAll(".perf-bar-row")) {
    bar.classList.add("is-visible");
  }
}

function wireStoryStage() {
  const dataEl = document.getElementById("gauntlet-story-data");
  const stage = document.getElementById("gauntlet-stage");
  if (!dataEl || !stage) return;

  const suites = JSON.parse(dataEl.textContent || "[]");
  if (!suites.length) return;

  const tabs = Array.from(document.querySelectorAll(".story-tab[data-suite]"));
  const rows = Array.from(document.querySelectorAll("tr[data-suite-row]"));
  const titleEl = document.getElementById("story-title");
  const kickerEl = document.getElementById("story-kicker");
  const summaryEl = document.getElementById("story-summary");
  const winLabelEl = document.getElementById("story-win-label");
  const winValEl = document.getElementById("story-win-value");
  const winSubEl = document.getElementById("story-win-sub");
  const axisEl = document.getElementById("story-axis-label");
  const dirEl = document.getElementById("story-direction");
  const barsEl = document.getElementById("story-bars");
  const ideLink = document.getElementById("story-ide-link");
  const jsonLink = document.getElementById("story-json-link");
  const sourceEl = document.getElementById("story-source");
  const howEl = document.getElementById("story-how");
  const whyEl = document.getElementById("story-why");
  const reproEl = document.getElementById("story-repro");
  const replayBtn = document.getElementById("lab-replay-btn");

  const durationMs = parseSlowDurationMs();
  const activeFrames = new Set();
  let currentBarNodes = [];
  let animationDone = false;

  function isStageInViewport() {
    const r = stage.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && r.bottom > 0 && r.top < window.innerHeight;
  }

  let stageVisible = isStageInViewport();
  let activeId =
    new URL(location.href).searchParams.get("suite") ||
    suiteIdFromHash(location.hash, suites) ||
    suites[0].id;

  function cancelPendingFrames() {
    for (const id of activeFrames) cancelAnimationFrame(id);
    activeFrames.clear();
  }

  function applyFinalBars() {
    cancelPendingFrames();
    for (const n of currentBarNodes) {
      n.fill.style.width = `${n.pct.toFixed(1)}%`;
      n.num.textContent = formatVal(n.bar.value, n.bar.decimals || 0, n.bar.unit || "");
    }
    stage.classList.add("is-animated");
    animationDone = true;
  }

  function animateBarNumber(el, from, to, decimals, unit) {
    if (REDUCED || !stageVisible || document.hidden) {
      el.textContent = formatVal(to, decimals, unit);
      return;
    }
    const start = performance.now();
    let frameId = 0;
    function tick(now) {
      activeFrames.delete(frameId);
      if (!stageVisible || document.hidden) {
        el.textContent = formatVal(to, decimals, unit);
        return;
      }
      const t = Math.min(1, (now - start) / durationMs);
      const eased = 1 - Math.pow(1 - t, 3);
      el.textContent = formatVal(from + (to - from) * eased, decimals, unit);
      if (t < 1) {
        frameId = requestAnimationFrame(tick);
        activeFrames.add(frameId);
      }
    }
    frameId = requestAnimationFrame(tick);
    activeFrames.add(frameId);
  }

  function describeSuite(suite, units) {
    kickerEl.textContent = suite.kicker;
    titleEl.textContent = suite.title;
    summaryEl.textContent = suite.summary;
    winLabelEl.textContent = suite.winLabel === "Clear advantage" ? "Recorded result" : suite.winLabel;
    winValEl.textContent = suite.winValue;
    winSubEl.textContent = suite.winSub;
    axisEl.textContent = suite.axis;
    if (dirEl && units.length) {
      const dirs = [...new Set(units.map(directionLabel))];
      dirEl.textContent = dirs.join(" · ");
    }
    ideLink.href = suite.ideHref;
    ideLink.textContent = suite.ideHref.includes("#project=") ? "Try in Web IDE →" :
      suite.ideHref.endsWith(".toml") ? "View manifest →" :
      suite.ideHref.endsWith(".json") ? "Open JSON receipt →" : "Open guide →";
    jsonLink.href = suite.jsonHref;
    sourceEl.textContent = suite.source;
    if (howEl) howEl.textContent = suite.how || suite.summary;
    if (whyEl) whyEl.textContent = suite.why || "";
    if (reproEl) reproEl.textContent = suite.repro || "./benchmarks/run_gauntlet.sh";
  }

  function renderSuite(id) {
    cancelPendingFrames();
    const suite = suites.find((s) => s.id === id) || suites[0];
    activeId = suite.id;

    for (const tab of tabs) {
      tab.tabIndex = tab.dataset.suite === suite.id ? 0 : -1;
      if (!tab.tabIndex) stage.setAttribute("aria-labelledby", tab.id);
      tab.setAttribute("aria-selected", tab.dataset.suite === suite.id ? "true" : "false");
    }
    for (const row of rows) {
      row.classList.toggle("is-highlighted", row.dataset.suiteRow === suite.id);
    }

    const units = [...new Set(suite.bars.map(bar => bar.unit))];
    describeSuite(suite, units);
    stage.classList.remove("is-animated");

    stageVisible = isStageInViewport();
    const instant = REDUCED || !stageVisible || document.hidden;
    const frag = document.createDocumentFragment();
    const barNodes = units.flatMap(unit => {
      const group = suite.bars.filter(bar => bar.unit === unit);
      const maximum = Math.max(...group.map(bar => bar.value));
      const axis = document.createElement("div");
      axis.className = "bar-unit";
      const scaleText = group.length > 1
        ? "0 – " + formatVal(maximum, Math.max(...group.map(b => b.decimals || 0)), unit)
        : unit;
      axis.textContent = `${scaleText} · ${directionLabel(unit)}`;
      frag.appendChild(axis);
      return group.map(bar => {
        const node = buildBarRow(bar, maximum, group.length, instant);
        frag.appendChild(node.row);
        return node;
      });
    });
    barsEl.replaceChildren(frag);
    currentBarNodes = barNodes;
    animationDone = false;

    if (instant) {
      applyFinalBars();
      return;
    }

    const outer = requestAnimationFrame(() => {
      activeFrames.delete(outer);
      const inner = requestAnimationFrame(() => {
        activeFrames.delete(inner);
        for (const n of barNodes) {
          n.fill.style.width = `${n.pct.toFixed(1)}%`;
          animateBarNumber(n.num, 0, n.bar.value, n.bar.decimals || 0, n.bar.unit || "");
        }
        stage.classList.add("is-animated");
        animationDone = true;
      });
      activeFrames.add(inner);
    });
    activeFrames.add(outer);
  }

  function choose(id) {
    renderSuite(id);
    const url = new URL(location.href);
    url.searchParams.set("suite", activeId);
    history.replaceState(null, "", url);
  }

  for (const [i, tab] of tabs.entries()) {
    tab.id = "story-tab-" + tab.dataset.suite;
    tab.setAttribute("aria-controls", stage.id);
    tab.addEventListener("click", () => choose(tab.dataset.suite));
    tab.addEventListener("keydown", event => {
      const index = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[event.key];
      if (index == null) return;
      event.preventDefault();
      const next = tabs[(index + tabs.length) % tabs.length];
      choose(next.dataset.suite);
      next.focus();
    });
  }
  for (const row of rows) {
    row.addEventListener("click", (ev) => {
      if (ev.target.closest("a")) return;
      choose(row.dataset.suiteRow);
      stage.scrollIntoView({block: "start"});
    });
  }
  if (replayBtn) {
    replayBtn.addEventListener("click", () => renderSuite(activeId));
  }
  if (typeof IntersectionObserver !== "undefined") {
    new IntersectionObserver((entries) => {
      for (const entry of entries) {
        stageVisible = entry.isIntersecting;
        if (!stageVisible && !animationDone) applyFinalBars();
      }
    }, { threshold: 0.01 }).observe(stage);
  }
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && !animationDone) applyFinalBars();
  });
  window.addEventListener("hashchange", () => {
    const hashSuite = suiteIdFromHash(location.hash, suites);
    if (hashSuite && hashSuite !== activeId) renderSuite(hashSuite);
    else if (!animationDone) applyFinalBars();
  });
  window.addEventListener("pageshow", () => {
    const hashSuite = suiteIdFromHash(location.hash, suites);
    if (hashSuite && hashSuite !== activeId) renderSuite(hashSuite);
    else if (!animationDone || currentBarNodes.some((n) => !n.fill.style.width)) applyFinalBars();
  });

  renderSuite(activeId);
}

function wireTableBars() {
  const bars = Array.from(document.querySelectorAll(".perf-bar-row"));
  if (!bars.length) return;
  const disclosures = Array.from(document.querySelectorAll("details.bench-disclosure"));
  for (const d of disclosures) {
    if (d.open) revealBarsIn(d);
    d.addEventListener("toggle", () => {
      if (d.open) revealBarsIn(d);
    });
  }
  if (REDUCED || typeof IntersectionObserver === "undefined") {
    bars.forEach((b) => b.classList.add("is-visible"));
    return;
  }
  const obs = new IntersectionObserver((entries) => {
    let delay = 0;
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      const el = entry.target;
      setTimeout(() => el.classList.add("is-visible"), delay);
      delay = Math.min(delay + 40, 280);
      obs.unobserve(el);
    }
  }, { threshold: 0 });
  for (const b of bars) {
    const r = b.getBoundingClientRect();
    if (r.width > 0 && r.height > 0 && r.bottom > 0 && r.top < window.innerHeight) {
      b.classList.add("is-visible");
    } else {
      obs.observe(b);
    }
  }
}

function wireStickyNav() {
  const links = Array.from(document.querySelectorAll(".lab-links a[href^='#']"));
  if (!links.length) return;
  const targets = links
    .map((a) => ({ link: a, el: document.querySelector(a.getAttribute("href")) }))
    .filter((item) => item.el);

  for (const item of targets) {
    item.link.addEventListener("click", (ev) => {
      ev.preventDefault();
      const details = item.el.closest("details");
      if (details) {
        details.hidden = false;
        details.open = true;
        revealBarsIn(details);
      }
      item.el.scrollIntoView({ behavior: REDUCED ? "auto" : "smooth", block: "start" });
      history.replaceState(null, "", item.link.getAttribute("href"));
    });
  }
  if (typeof IntersectionObserver === "undefined") return;
  const navObs = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      for (const item of targets) {
        item.link.classList.toggle("lab-link-active", item.el === entry.target);
      }
    }
  }, { rootMargin: "-18% 0px -65% 0px", threshold: 0 });
  targets.forEach((item) => navObs.observe(item.el));
  if (targets[0]) targets[0].link.classList.add("lab-link-active");
}

function wireWorkbenchFilters() {
  const buttons = Array.from(document.querySelectorAll(".lab-filter-btn[data-filter]"));
  const items = Array.from(document.querySelectorAll(".lab-workbench details.bench-disclosure[data-cat]"));
  if (!buttons.length || !items.length) return;
  function applyFilter(cat) {
    for (const btn of buttons) {
      btn.setAttribute("aria-pressed", btn.dataset.filter === cat ? "true" : "false");
    }
    for (const item of items) {
      item.hidden = cat !== "all" && item.dataset.cat !== cat;
    }
  }
  for (const btn of buttons) {
    btn.addEventListener("click", () => applyFilter(btn.dataset.filter));
  }
}

function openHashDisclosure() {
  if (!location.hash || location.hash.length < 2) return;
  const target = document.getElementById(location.hash.slice(1));
  if (!target) return;
  let cur = target;
  while (cur) {
    if (cur.tagName === "DETAILS") {
      cur.hidden = false;
      cur.open = true;
      revealBarsIn(cur);
    }
    cur = cur.parentElement;
  }
}

function initLabMotion() {
  wireWorkbenchFilters();
  openHashDisclosure();
  window.addEventListener("hashchange", openHashDisclosure);
  window.addEventListener("pageshow", openHashDisclosure);
  wireStickyNav();
  wireStoryStage();
  wireTableBars();
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", initLabMotion);
} else {
  initLabMotion();
}
