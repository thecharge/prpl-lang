// External strict-CSP script for PRPL Docs Portal:
// - Mermaid diagram rendering with securityLevel: "strict" and sndv.xyz dark theme
// - Client-side search backed by assets/search_index.json (zero innerHTML, pure DOM nodes)
(function () {
  "use strict";

  const drawer = document.querySelector(".nav-drawer");
  const narrow = matchMedia("(max-width: 780px)");
  if (drawer) {
    const adapt = () => { drawer.open = !narrow.matches; };
    adapt();
    narrow.addEventListener("change", adapt);
  }

  // 1. Strict-mode Mermaid initialization with sndv.xyz dark palette
  if (window.mermaid && document.querySelector(".mermaid")) {
    window.mermaid.initialize({
      startOnLoad: false,
      theme: "dark",
      securityLevel: "strict",
      themeVariables: {
        darkMode: true,
        background: "#242424",
        primaryColor: "#333333",
        primaryTextColor: "#f3f5f6",
        primaryBorderColor: "#f8bb5c",
        secondaryColor: "#303337",
        secondaryTextColor: "#f3f5f6",
        secondaryBorderColor: "#97c4cf",
        tertiaryColor: "#3d3d3d",
        tertiaryTextColor: "#f3f5f6",
        tertiaryBorderColor: "#8caeaf",
        lineColor: "#b9babb",
        textColor: "#f3f5f6",
        mainBkg: "#333333",
        nodeBorder: "#666666",
        clusterBkg: "#2b2b2b",
        clusterBorder: "#666666",
        edgeLabelBackground: "#242424",
        fontFamily: '"Inter Variable", "Inter", system-ui, sans-serif',
      },
    });
    try {
      window.mermaid.run({ nodes: document.querySelectorAll(".mermaid") });
    } catch (_) {
      // Keep raw diagram source visible if a diagram fails to parse
    }
  }

  // 2. Client-side full-site search backed by assets/search_index.json (with kb.json fallback)
  const input = document.getElementById("doc-search-input");
  const resultsBox = document.getElementById("doc-search-results");
  if (!input || !resultsBox) return;

  const prefix = document.body.dataset.prefix || "";
  let indexCache = null;

  async function ensureIndex() {
    if (indexCache) return indexCache;
    try {
      const resp = await fetch(`${prefix}assets/search_index.json`);
      if (resp.ok) {
        const data = await resp.json();
        if (Array.isArray(data) && data.length) {
          indexCache = data;
          return indexCache;
        }
      }
    } catch (_) {
      /* fallback below */
    }
    try {
      const resp = await fetch(`${prefix}docs/kb.json`);
      if (!resp.ok) return [];
      const data = await resp.json();
      indexCache = (Array.isArray(data) ? data : []).map((e) => ({
        title: e.title || e.id || "Topic",
        href: String(e.id || "").startsWith("00-readme/")
          ? "README.html"
          : `${e.id}.html`,
        text: `${e.summary || ""} ${e.code || ""}`,
      }));
    } catch (_) {
      indexCache = [];
    }
    return indexCache;
  }

  function clearResults() {
    while (resultsBox.firstChild) resultsBox.removeChild(resultsBox.firstChild);
    resultsBox.hidden = true;
  }

  input.addEventListener("input", async () => {
    const q = input.value.trim().toLowerCase();
    if (!q) {
      clearResults();
      return;
    }
    const entries = await ensureIndex();
    const matches = entries
      .filter((e) => {
        const hay = `${e.title || ""} ${e.href || ""} ${e.text || ""}`.toLowerCase();
        return hay.includes(q);
      })
      .slice(0, 10);

    while (resultsBox.firstChild) resultsBox.removeChild(resultsBox.firstChild);
    if (!matches.length) {
      const empty = document.createElement("div");
      empty.className = "search-empty";
      empty.textContent = "No matching pages.";
      resultsBox.appendChild(empty);
      resultsBox.hidden = false;
      return;
    }
    for (const m of matches) {
      const a = document.createElement("a");
      a.className = "search-hit";
      a.href = `${prefix}${m.href}`;
      const title = document.createElement("strong");
      title.textContent = String(m.title || m.href || "Topic");
      const meta = document.createElement("span");
      meta.textContent = String(m.href || "");
      a.appendChild(title);
      a.appendChild(meta);
      resultsBox.appendChild(a);
    }
    resultsBox.hidden = false;
  });

  document.addEventListener("keydown", (ev) => {
    if (
      ev.key === "/" &&
      document.activeElement !== input &&
      !ev.ctrlKey &&
      !ev.metaKey &&
      !ev.altKey &&
      !/^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName || "")
    ) {
      ev.preventDefault();
      input.focus();
    } else if (ev.key === "Escape" && !resultsBox.hidden) {
      clearResults();
      input.blur();
    }
  });

  document.addEventListener("click", (ev) => {
    if (!resultsBox.contains(ev.target) && ev.target !== input) {
      resultsBox.hidden = true;
    }
  });
})();
