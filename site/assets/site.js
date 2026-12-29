// External strict-CSP script for PRPL Docs Portal:
// - Mermaid diagram rendering with securityLevel: "strict" and sndv.xyz dark theme
// - Client-side search backed by assets/search_index.json (zero innerHTML, pure DOM nodes)
(function () {
  "use strict";

  const drawer = document.querySelector(".nav-drawer");
  const codeWidth = new ResizeObserver(entries => {
    for (const {target} of entries) {
      if (target.scrollWidth > target.clientWidth) target.tabIndex = 0;
      else target.removeAttribute("tabindex");
    }
  });
  document.querySelectorAll(".code-block > pre").forEach(pre => codeWidth.observe(pre));

  // 0. Copy-to-clipboard buttons for every <pre> code block site-wide
  async function writeClipboard(text) {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return;
    }
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.setAttribute("readonly", "");
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    document.body.removeChild(ta);
  }

  function makeCopyButton(pre) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "copy-code-btn";
    btn.textContent = "Copy";
    btn.setAttribute("aria-label", "Copy code to clipboard");
    let resetTimer = null;
    btn.addEventListener("click", async () => {
      const code = pre.querySelector("code");
      const text = (code ? code.textContent : pre.textContent) || "";
      try {
        await writeClipboard(text.trimEnd());
        btn.textContent = "Copied";
        btn.classList.add("copied");
      } catch {
        btn.textContent = "Failed";
      }
      clearTimeout(resetTimer);
      resetTimer = setTimeout(() => {
        btn.textContent = "Copy";
        btn.classList.remove("copied");
      }, 1600);
    });
    return btn;
  }

  document.querySelectorAll("pre").forEach(pre => {
    if (pre.dataset.copyWired || pre.closest(".mermaid-wrap") || pre.classList.contains("no-copy")) return;
    const block = pre.closest(".code-block");
    if (block && (block.querySelector("button") || document.querySelector('script[src*="explore.js"]'))) return;
    pre.dataset.copyWired = "1";
    const btn = makeCopyButton(pre);
    const bar = block ? block.querySelector(".code-bar") : null;
    if (bar) {
      bar.appendChild(btn);
      return;
    }
    const wrap = document.createElement("div");
    wrap.className = "pre-copy-wrap";
    pre.parentNode.insertBefore(wrap, pre);
    wrap.appendChild(pre);
    wrap.appendChild(btn);
  });
  const finder = document.querySelector(".syntax-finder");
  if (finder) {
    const query = finder.querySelector("input");
    const list = finder.querySelector("details");
    const count = finder.querySelector("[aria-live]");
    const items = [...list.querySelectorAll("li")];
    query.addEventListener("input", () => {
      const term = query.value.trim().toLowerCase();
      let total = 0;
      for (const item of items) {
        item.hidden = !item.textContent.toLowerCase().includes(term);
        if (!item.hidden) total++;
      }
      list.open = true;
      count.textContent = total ? "(" + total + ")" : "No matches";
    });
    query.addEventListener("keydown", event => {
      if (event.key === "Escape") list.open = false;
      if (event.key === "Enter") {
        const key = query.value.trim().toLowerCase();
        const exact = items.find(item => item.firstChild.firstChild.textContent.trim().toLowerCase() === key);
        (exact?.firstChild || list.querySelector("li:not([hidden]) a"))?.click();
      }
    });
  }
  const narrow = matchMedia("(max-width: 780px)");
  if (drawer) {
    const adapt = () => { drawer.open = !narrow.matches; };
    adapt();
    narrow.addEventListener("change", adapt);
  }

  document.addEventListener("click", event => {
    const link = event.target.closest("a[href]");
    if (!link || link.origin !== location.origin) return;
    const ide = new URL(document.body.dataset.prefix + "ide/", document.baseURI);
    if (link.pathname !== ide.pathname && link.pathname !== ide.pathname + "index.html") return;
    const lesson = new URL(location.href);
    const heading = [...document.querySelectorAll("main :is(h1,h2,h3)[id]")]
      .filter(el => el.compareDocumentPosition(link) & Node.DOCUMENT_POSITION_FOLLOWING).at(-1);
    if (heading) lesson.hash = heading.id;
    try { sessionStorage.setItem("prpl.lesson", lesson.href); } catch { /* Storage is optional. */ }
  });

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
    document.querySelectorAll(".mermaid").forEach(renderFigure);
  }

  async function renderFigure(node) {
    try {
      const figure = node.closest("[data-diagram]");
      const bytes = new TextEncoder().encode(node.textContent);
      const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
      const stamp = [...digest].map(n => n.toString(16).padStart(2, "0")).join("");
      if (stamp !== figure.dataset.diagram) throw new Error();
      await window.mermaid.run({ nodes: [node] });
    } catch {
      node.textContent = "Diagram unavailable. Reload the page to try again.";
      node.setAttribute("role", "alert");
      node.dataset.processed = "unavailable";
    }
  }

  // 2. Client-side full-site search backed by assets/search_index.json (with kb.json fallback)
  const input = document.getElementById("doc-search-input");
  const resultsBox = document.getElementById("doc-search-results");
  if (!input || !resultsBox) return;

  const prefix = document.body.dataset.prefix || "";
  let indexCache = null;

  function lessonHref(id) {
    if (id === "syntax/replace-reading") return "PRPL-Syntax.html#replace-one-reading";
    return String(id).startsWith("00-readme/") ? "README.html" : `${id}.html`;
  }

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
        section: String(e.id).startsWith("language/") ? "Learn" : "Reference",
        title: e.title || e.id || "Topic",
        href: lessonHref(e.id),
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
    if (input.value.trim().toLowerCase() !== q) return;
    const matches = entries
      .filter((e) => {
        const hay = `${e.section || ""} ${e.title || ""} ${e.href || ""} ${e.text || ""}`.toLowerCase();
        return hay.includes(q);
      })
      .sort((a, b) => Number(b.title.toLowerCase().includes(q)) - Number(a.title.toLowerCase().includes(q)))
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
      meta.textContent = m.section + " · " + m.href;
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
