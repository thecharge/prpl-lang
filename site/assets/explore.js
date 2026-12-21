// Keep the links, source inventory and chapter map usable before hydration.
(() => {
  const gallery = document.querySelector(".ex-gallery");
  if (gallery) {
    const buttons = [...gallery.querySelectorAll("button")];
    const select = (current) => {
      for (const button of buttons) {
        const active = button === current;
        button.setAttribute("aria-pressed", String(active));
        document.getElementById(button.getAttribute("aria-controls")).hidden = !active;
      }
    };
    for (const button of buttons) button.addEventListener("click", () => select(button));
    select(buttons[0]);
    gallery.querySelector(".ex-select").hidden = false;
  }

  const library = document.querySelector(".library");
  if (library) {
    const tools = library.querySelector(".library-tools");
    const input = tools.querySelector("input");
    const category = tools.querySelector("select");
    const update = () => {
      let count = 0;
      const terms = input.value.toLowerCase().trim().split(/\s+/);
      for (const row of library.querySelectorAll("li")) {
        const path = row.querySelector("a").textContent.toLowerCase();
        row.hidden = (category.value && category.value !== row.dataset.kind) ||
          !terms.every(term => path.includes(term));
        if (!row.hidden) count++;
      }
      tools.querySelector("output").textContent = count ? count + (count === 1 ? " file" : " files") : "No files found";
      library.querySelector("ul").scrollTop = 0;
    };
    const viewer = library.querySelector("dialog");
    if (viewer.showModal && location.protocol !== "file:") {
      const code = viewer.querySelector("code");
      const editor = viewer.querySelector(".open-ide");
      let request;
      viewer.addEventListener("close", () => request.abort());
      library.querySelector("ul").addEventListener("click", async event => {
        const link = event.target.closest("a");
        if (!link || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        viewer.querySelector("#file-path").textContent = link.textContent;
        viewer.querySelector("[download]").href = link.href;
        editor.hidden = !link.dataset.ide;
        if (!editor.hidden) editor.href = "../ide/index.html" + link.dataset.ide;
        code.textContent = "Loading…";
        viewer.showModal();
        viewer.querySelector("pre").scrollTo(0, 0);
        request = new AbortController();
        const {signal} = request;
        try {
          const response = await fetch(link.href, {signal});
          if (!response.ok) throw new Error(response.statusText);
          const source = await response.text();
          if (!signal.aborted) code.textContent = source;
        } catch {
          if (!signal.aborted) code.textContent = "Could not load this file. Try the download link.";
        }
      });
    }
    tools.hidden = false;
    input.addEventListener("input", update);
    category.addEventListener("change", update);
    update();
  }

  for (const block of document.querySelectorAll(".code-block")) {
    const bar = block.querySelector(".code-bar");
    const code = block.querySelector("pre code");
    if (!bar || !code) continue;
    const copy = document.createElement("button");
    copy.type = "button";
    copy.textContent = "Copy";
    copy.setAttribute("aria-live", "polite");
    copy.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(code.textContent);
        copy.textContent = "Copied";
      } catch {
        const range = document.createRange();
        range.selectNodeContents(code);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        copy.textContent = "Text selected";
      }
      setTimeout(() => { copy.textContent = "Copy"; }, 1800);
    });
    const wrap = document.createElement("button");
    wrap.type = "button";
    wrap.textContent = "Wrap";
    wrap.setAttribute("aria-pressed", "false");
    wrap.addEventListener("click", () => {
      wrap.setAttribute("aria-pressed", String(block.classList.toggle("wrap-source")));
    });
    bar.append(wrap, copy);
  }

  const figure = document.querySelector(".lens");
  if (!figure) return;
  const [metric, clients] = figure.querySelectorAll("select");
  const results = JSON.parse(figure.dataset.results);
  const container = figure.querySelector(".lens-plot");
  function draw() {
    const key = metric.value;
    const factor = {rps: 1, p95_time: 1000, recall: 100}[key];
    const series = Object.entries(results).map(([name, rows]) => ({
      name, points: rows.filter(row => row.parallel === Number(clients.value))
        .sort((a, b) => a.ef - b.ef).map(row => ({x: row.ef, value: row[key] * factor}))
    }));
    const max = Math.max(...series.flatMap(s => s.points.map(p => p.value)));
    const scale = key === "recall" ? 100 : Math.ceil(max * 1.05);
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 360 133");
    svg.setAttribute("aria-hidden", "true");
    function node(tag, attrs, text) {
      const el = document.createElementNS(svg.namespaceURI, tag);
      for (const [name, value] of Object.entries(attrs)) el.setAttribute(name, value);
      if (text != null) el.textContent = text;
      svg.append(el);
    }
    const start = key === "recall" ? Math.floor(Math.min(...series.flatMap(s => s.points.map(p => p.value)))) : 0;
    for (let i = 0; i <= 4; i++) {
      const y = 12 + i * 23;
      node("line", {x1: 50, x2: 350, y1: y, y2: y, class: "grid-line"});
      if (!(i % 2)) node("text", {x: 43, y: y+4, "text-anchor":"end"}, scale - i*(scale-start)/4);
    }
    const table = document.createElement("table");
    const row = table.insertRow();
    const cell = (tr, value, tag="td") => {
      const el = document.createElement(tag);
      el.textContent = value;
      tr.append(el);
    };
    cell(row, "Engine", "th");
    series[0].points.forEach(p => cell(row, "ef " + p.x, "th"));
    for (const [index, {name, points}] of series.entries()) {
      const tr = table.insertRow();
      tr.className = name;
      cell(tr, index ? "Qdrant" : "PRPL", "th");
      const coords = points.map(({value}, i) => [78 + i*245/(points.length-1), 104 - 92*(value-start)/(scale-start)]);
      node("polyline", {points:coords.join(" "), class:name});
      coords.forEach(([x, y], i) => {
        if (index) node("rect", {x:x-3, y:y-3, width:6, height:6, class:name});
        else node("circle", {cx:x, cy:y, r:5, class:name});
        if (!index) node("text", {x, y:124, "text-anchor":"middle"}, "ef " + points[i].x);
        cell(tr, points[i].value.toFixed(key === "rps" ? 0 : 2));
      });
    }
    container.replaceChildren(svg, table);
  }
  figure.addEventListener("change", draw);
  draw();
  figure.hidden = false;
})();
