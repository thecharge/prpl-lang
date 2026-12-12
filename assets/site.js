// External strict-CSP script for PRPL Docs Portal:
// - Mermaid diagram rendering with securityLevel: "strict"
// - Client-side kb.json search (zero innerHTML, pure DOM nodes)
(function () {
  "use strict";

  // 1. Strict-mode Mermaid initialization
  if (window.mermaid && document.querySelector(".mermaid")) {
    window.mermaid.initialize({
      startOnLoad: false,
      theme: "dark",
      securityLevel: "strict",
    });
    try {
      window.mermaid.run({ nodes: document.querySelectorAll(".mermaid") });
    } catch (_) {
      // keep raw diagram source visible if a diagram fails to parse
    }
  }

  // 2. Client-side search backed by site/docs/kb.json
  const input = document.getElementById("doc-search-input");
  const resultsBox = document.getElementById("doc-search-results");
  if (!input || !resultsBox) return;

  const prefix = document.body.dataset.prefix || "";
  let kbCache = null;

  async function ensureKb() {
    if (kbCache) return kbCache;
    try {
      const resp = await fetch(`${prefix}docs/kb.json`);
      if (!resp.ok) return [];
      const data = await resp.json();
      kbCache = Array.isArray(data) ? data : [];
    } catch (_) {
      kbCache = [];
    }
    return kbCache;
  }

  function targetHref(entryId) {
    if (entryId.startsWith("00-readme/")) return `${prefix}README.html`;
    if (entryId.startsWith("language/") || entryId.startsWith("internals/")) {
      return `${prefix}${entryId}.html`;
    }
    return `${prefix}index.html`;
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
    const entries = await ensureKb();
    const matches = entries
      .filter((e) => {
        const hay = `${e.title || ""} ${e.id || ""} ${e.summary || ""} ${e.code || ""}`.toLowerCase();
        return hay.includes(q);
      })
      .slice(0, 8);

    while (resultsBox.firstChild) resultsBox.removeChild(resultsBox.firstChild);
    if (!matches.length) {
      const empty = document.createElement("div");
      empty.className = "search-empty";
      empty.textContent = "No matching chapters.";
      resultsBox.appendChild(empty);
      resultsBox.hidden = false;
      return;
    }
    for (const m of matches) {
      const a = document.createElement("a");
      a.className = "search-hit";
      a.href = targetHref(String(m.id || ""));
      const title = document.createElement("strong");
      title.textContent = String(m.title || m.id || "Topic");
      const meta = document.createElement("span");
      meta.textContent = String(m.id || "");
      a.appendChild(title);
      a.appendChild(meta);
      resultsBox.appendChild(a);
    }
    resultsBox.hidden = false;
  });

  document.addEventListener("click", (ev) => {
    if (!resultsBox.contains(ev.target) && ev.target !== input) {
      resultsBox.hidden = true;
    }
  });
})();
