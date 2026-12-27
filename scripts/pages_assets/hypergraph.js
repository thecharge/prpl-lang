import init, {prpl_check, prpl_hypergraph} from "../ide/pkg/prpl_wasm_web.js";

const panel = document.querySelector("#hypergraph");
const input = panel.querySelector("textarea");
const output = panel.querySelector("output");
const list = panel.querySelector("ol");
const filter = panel.querySelector("select");
const build = panel.querySelector("[data-index]");
const reset = panel.querySelector("[data-reset]");

function clear(message, state) {
  panel.dataset.state = state;
  list.replaceChildren();
  filter.replaceChildren();
  filter.disabled = true;
  output.textContent = message;
}

function render(graph) {
  const edges = graph.relations.filter(row => !filter.value || row[0] === filter.value);
  output.textContent = `${graph.nodes} nodes · ${edges.length} of ${graph.edges} hyperedges · ${graph.calls} calls · ${graph.mutable_sites} mutation sites`;
  list.replaceChildren();
  for (const row of edges) {
    const item = document.createElement("li");
    for (const key of row) {
      const code = document.createElement("code");
      code.textContent = key;
      if (item.childElementCount) item.append(" · ");
      item.append(code);
    }
    list.append(item);
  }
}

function index() {
  clear("", "ready");
  try {
    const check = JSON.parse(prpl_check(input.value, "risk.prpl", 2, "{}"));
    if (check.exit_code) return clear(check.output, "error");
    const graph = JSON.parse(prpl_hypergraph(input.value, "risk.prpl"));
    filter.add(new Option("All relations", ""));
    for (const key of new Set(graph.relations.map(row => row[0]))) {
      filter.add(new Option(key.replace(/^idx:/, ""), key));
    }
    filter.disabled = false;
    filter.onchange = () => render(graph);
    render(graph);
  } catch (error) {
    clear(String(error), "error");
  }
}

try {
  await init();
  build.disabled = reset.disabled = false;
  build.addEventListener("click", index);
  reset.addEventListener("click", () => {
    input.value = input.defaultValue;
    index();
  });
  input.addEventListener("input", () => clear("Build the index to see your changes.", "edited"));
  index();
} catch (error) {
  clear(String(error), "error");
}
