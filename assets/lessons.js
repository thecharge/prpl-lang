import {runInWorker} from "../ide/wasm-bridge.js";
import {commandOutput} from "../ide/commands.js";
import {messages} from "../ide/messages.js";

const catalog = fetch(new URL("./lessons.json", import.meta.url)).then(response => {
  if (!response.ok) throw new Error(messages.lessonFilesUnavailable);
  return response.json();
});

function connect(section) {
  const input = section.querySelector("textarea");
  const output = section.querySelector("output");
  const run = section.querySelector("[data-run]");
  let version = 0;

  function clear() {
    version += 1;
    output.textContent = "";
    section.dataset.state = "ready";
    run.setAttribute("aria-disabled", "false");
  }

  input.addEventListener("input", clear);
  section.querySelector("[data-reset]").addEventListener("click", () => {
    input.value = input.defaultValue;
    clear();
    input.focus();
  });
  run.addEventListener("click", async () => {
    if (run.getAttribute("aria-disabled") === "true") return;
    const request = ++version;
    run.setAttribute("aria-disabled", "true");
    output.textContent = messages.running;
    try {
      const {files, edit, entry} = (await catalog)[section.dataset.lesson];
      const inputs = {...files, [edit]: input.value};
      const result = await runInWorker("vm", {
        source: inputs[entry], options: {fileName: entry, files: inputs},
      });
      if (request !== version) return;
      output.textContent = commandOutput(result).trimEnd();
      section.dataset.state = result.exit_code === 0 ? "success" : "error";
    } catch (error) {
      if (request !== version) return;
      output.textContent = error.message;
      section.dataset.state = "error";
    } finally {
      if (request === version) run.setAttribute("aria-disabled", "false");
    }
  });
  clear();
}

document.querySelectorAll("[data-lesson]").forEach(connect);
