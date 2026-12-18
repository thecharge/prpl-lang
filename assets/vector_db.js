(async () => {
  const get = name => document.getElementById("graph-" + name);
  const svg = get("map");
  const read = async file => {
    const response = await fetch("benchmarks/" + file);
    if (!response.ok) throw new Error(file);
    return response.text();
  };
  function draw(tag, attrs, label = "") {
    const node = document.createElementNS(svg.namespaceURI, tag);
    for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
    node.textContent = label;
    svg.append(node);
  }
  function rates(log) {
    const values = new Map();
    for (const match of log.matchAll(/cores=(\d+) parallel=(\d+) RPS=([\d.]+) Recall@10=1\.0/g)) {
      values.set(match[1] + "/" + match[2], match[3]);
    }
    for (const n of [16, 100]) {
      const row = get("throughput").insertRow();
      for (const value of [n, values.get("1/" + n), values.get("4/" + n)]) {
        if (!value) throw new Error("Missing scaling result");
        row.insertCell().textContent = value;
      }
    }
  }
  const lines = (await read("traversal.jsonl")).trim().split("\n").map(line => JSON.parse(line));
  const result = lines.pop();
  const frames = lines.flatMap(layer => layer.seen.map((row, i) => ({layer, row, i})));
  const x = row => 94 + row * 826 / (result.count - 1);
  function arcs(row, edges, y) {
    for (const end of edges) {
      const height = 28 + Math.min(98, Math.abs(x(row) - x(end)) / 3);
      draw("path", {class: "link", d: "M" + x(row) + " " + y + " Q" +
        (x(row) + x(end)) / 2 + " " + (y - height) + " " + x(end) + " " + y});
    }
  }
  function highlighted(frame, layer, row) {
    if (!frame) return !layer.level && result.ranked.includes(row);
    return frame.layer === layer && row === frame.row;
  }
  function layerPlot(layer, y, frame) {
    const on = frame?.layer === layer;
    const visited = !frame || layer.level > frame.layer.level ? layer.seen :
      on ? layer.seen.slice(0, frame.i + 1) : [];
    draw("text", {x: 12, y: y + 6, class: on ? "active" : ""}, "L" + layer.level);
    draw("line", {x1: 78, y1: y, x2: 940, y2: y, class: "rail"});
    for (const {row, edges} of layer.links) {
      const current = highlighted(frame, layer, row);
      if (on && current) arcs(row, edges, y);
      const kind = current ? "active" : visited.includes(row) ? "seen" : "point";
      draw("circle", {cx: x(row), cy: y, r: current ? 8 : 5, class: kind});
      if (on && current) draw("text", {x: x(row), y: y + 29, "text-anchor":"middle", class: "active"}, row);
    }
  }
  const seek = get("seek");
  seek.max = frames.length;
  let timer;
  function pause() {
    clearInterval(timer);
    timer = null;
    get("play").textContent = "Play";
  }
  function show(index) {
    seek.value = index;
    index = Number(seek.value);
    const frame = frames[index];
    svg.replaceChildren();
    const target = x(result.target);
    draw("line", {x1:target, x2:target, y1:35, y2:355, class:"target"});
    draw("text", {x:target, y:22, "text-anchor":"middle", class:"active"}, "Query · " + result.target);
    lines.forEach((layer, i) => layerPlot(layer, 105 + i * 120, frame));
    get("position").textContent = (index + 1) + " / " + (frames.length + 1);
    get("step").textContent = frame ? "Layer " + frame.layer.level + " · Score row " + frame.row +
      " · Visit " + (frame.i + 1) + " of " + frame.layer.seen.length : "Compare original distances · Final ranking";
    get("result").textContent = frame ? "Entered at row " + frame.layer.entry +
      " · Scored here: " + frame.layer.seen.slice(0, frame.i + 1).join(" ") :
      "Candidates " + lines.at(-1).rows.join(" ") + " → Nearest " + result.ranked.join(" · ");
    if (!frame) pause();
  }
  const go = index => { pause(); show(index); };
  get("next").onclick = () => go(+seek.value + 1);
  get("back").onclick = () => go(+seek.value - 1);
  get("reset").onclick = () => go(0);
  seek.oninput = () => go(+seek.value);
  get("play").onclick = () => {
    if (timer) return pause();
    if (+seek.value === frames.length) show(0);
    get("play").textContent = "Pause";
    timer = setInterval(() => show(+seek.value + 1), 700);
  };
  show(0);
  rates(await read("scaling.txt"));
  const runs = await Promise.all(["reference.json","candidate.json"].map(async file => JSON.parse(await read(file))));
  for (const run of runs.flat()) {
    const row = get("reference").insertRow();
    const latency = [run.mean_time, run.p95_time, run.p99_time].map(value => (value * 1000).toFixed(2));
    const values = [run.name.startsWith("prpl-") ? "PRPL" : "Qdrant", run.parallel, run.ef, run.rps.toFixed(2),
      ...latency, (run.peakKiB / 1024).toFixed(2), run.recall.toFixed(5)];
    for (const value of values) row.insertCell().textContent = value;
  }
})().catch(error => {
  document.getElementById("graph-step").textContent = "Replay unavailable. Check the recorded files.";
  console.error(error);
});
