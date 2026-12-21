import {createView} from "./loom-view.js";
import {blood} from "./blood.js";
import {horizon} from "./horizon.js";
import {vault} from "./vault.js";

const el = id => document.getElementById(id);
const number = n => n.toLocaleString("en-US");
const program = el("program");
const original = program.value;
let source = original;
let worker;
let timer;

function cancel() {
  clearTimeout(timer);
  worker?.terminate();
  worker = null;
}

function fail(message) {
  cancel();
  if (el("verdict")) el("verdict").textContent = "Run stopped";
  if (el("pairs")) el("pairs").textContent = "No new result";
  el("runtime").textContent = "Run stopped · fix the source or restore the original.";
  el("failure").hidden = false;
  el("failure").textContent = message;
}

function run(args, display, design) {
  cancel();
  const jit = Boolean(el("vault"));
  el("failure").hidden = true;
  el("runtime").textContent = "Running PRPL in WebAssembly…";
  worker = new Worker(new URL("./experiment-worker.js", import.meta.url), {type: "module"});
  timer = setTimeout(() => fail("Run exceeded 30 seconds."), 30000);
  worker.onerror = event => fail(event.message || "Worker failed to load.");
  worker.onmessage = ({data}) => {
    cancel();
    if (data.error) return fail(data.error);
    try {
      display(data.answer,data);
      const count = jit ? number(data.answer.length)+" bytes · compiled" : number(data.steps)+" steps";
      el("runtime").textContent = "WASM · "+count+" · "+number(data.ms)+" ms";
    } catch (error) {
      fail("Unexpected output. " + error.message);
    }
  };
  worker.postMessage({source, args, design, jit});
}

async function loom() {
  const view = await createView(el("sculpture"));
  const sliders = [...document.querySelectorAll(".lab-controls input")];
  const presets = [...document.querySelectorAll("[data-loom]")];
  const values = () => sliders.map(input => input.value);
  function reflect() {
    for (const input of sliders) input.previousElementSibling.value = input.value;
    for (const btn of presets) btn.setAttribute("aria-pressed", btn.dataset.loom === values().join(","));
  }
  function compute() {
    reflect();
    el("stl").disabled = true;
    el("cad").disabled = true;
    el("links").textContent = "…";
    el("pairs").textContent = "Updating paths…";
    run(values(), (scene,metrics) => {
      view.update(scene);
      el("vm-peak").textContent = number(metrics.peak) + " B";
      el("links").textContent = number(scene.stats.linked);
      el("pairs").textContent = "of " + number(scene.stats.pairs) + " pairs · " + scene.stats.uncertain + " uncertain";
      el("stl").disabled = false;
      el("cad").disabled = false;
    });
  }
  for (const btn of presets) btn.onclick = () => {
    btn.dataset.loom.split(",").forEach((value,i) => { sliders[i].value = value; });
    compute();
  };
  for (const input of sliders) {
    input.oninput = reflect;
    input.onchange = compute;
  }
  el("stl").onclick = () => view.download();
  el("cad").onclick = () => run(["--cad", ...values()], model => {
    if (!Array.isArray(model.commands)) throw Error("Expected SolidCraft commands.");
    const data = new Blob([JSON.stringify(model,null,2)], {type:"application/json"});
    const link = document.createElement("a");
    link.href = URL.createObjectURL(data);
    link.download = "hopf-loom.json";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href),1000);
  });
  return compute;
}

const rowsOf = columns => Array.from({length: 4}, (_, y) =>
  columns.map(value => value & (1 << y) ? "#" : ".").join(""));

function drawGrid(id, columns, compare = columns) {
  const grid = el(id);
  const rows = rowsOf(columns);
  grid.replaceChildren();
  grid.setAttribute("aria-label", rows.join(" / "));
  rows.forEach((row,y) => [...row].forEach((pixel,x) => {
    const cell = document.createElement("span");
    if (pixel === "#") cell.className = "live";
    if ((columns[x] ^ compare[x]) & (1 << y)) {
      if (id === "shared") cell.textContent = "?";
      else cell.classList.add("changed");
    }
    grid.append(cell);
  }));
}

function life() {
  let target;
  let replay;
  const cells = Array.from({length: 60}, (_, i) => {
    const cell = document.createElement("button");
    cell.disabled = true;
    const x = i % 15, y = Math.floor(i / 15);
    cell.setAttribute("aria-label", "Row " + (y+1) + ", column " + (x+1));
    cell.onclick = () => {
      target[x] ^= 1 << y;
      redraw();
    };
    el("pixels").append(cell);
    return cell;
  });
  function redraw() {
    cancel();
    cells.forEach((cell,i) => {
      cell.disabled = false;
      cell.setAttribute("aria-pressed", Boolean(target[i%15] & (1 << Math.floor(i/15))));
    });
    el("reverse").disabled = true;
    for (const key of ["edits","ways","fixed"]) el(key).textContent = "—";
    for (const key of ["image","shared","seed"]) el(key).replaceChildren();
    el("verdict").textContent = "";
    el("runtime").textContent = "Target changed · select Find the past.";
  }
  function compute() {
    if (target) redraw();
    el("verdict").textContent = "Searching…";
    const args = target ? ["--json", ...rowsOf(target)] : ["--json"];
    run(args, answer => {
      const valid = ["target","seed","image","high","low"].every(key => answer[key]?.length === 15);
      if (!valid) throw new Error("Expected 15 columns.");
      target = answer.target;
      replay = answer.image;
      redraw();
      el("verdict").textContent = answer.edits === 0 ? "Exact match" : "Impossible in one tick";
      for (const key of ["edits","ways","fixed"]) el(key).textContent = number(answer[key]);
      drawGrid("seed",answer.seed);
      drawGrid("image",answer.image,target);
      drawGrid("shared",answer.low,answer.high);
      el("reverse").disabled = false;
    });
  }
  el("solve").onclick = compute;
  el("reverse").onclick = () => { target = replay.slice(); compute(); };
  el("logo").onclick = () => {
    cells.forEach(cell => { cell.disabled = true; });
    el("reverse").disabled = true;
    target = null;
    compute();
  };
  el("blink").onclick = () => { target = Array(15).fill(0); target.fill(2,6,9); compute(); };
  el("clear").onclick = () => { target = Array(15).fill(0); redraw(); };
  return compute;
}

const compute = el("vault") ? vault(run,fail) : el("sculpture") ? await loom().catch(error => () => fail(error.message)) :
  el("blood") ? blood(run) : el("horizon") ? horizon(run) : life();
el("run-source").onclick = () => {
  source = program.value;
  compute();
  el("runtime").scrollIntoView({block:"center"});
};
el("restore").onclick = () => {
  source = program.value = original;
  compute();
};
document.querySelector('a[href="#source"]').onclick = () => { el("source").open = true; };
compute();
