// Execute a command against the selected browser or native engine.
import { messages } from "./messages.js";
import { appendOutput, renderOtelSpans } from "./telemetry.js";
import { runInWorker } from "./wasm-bridge.js";

const element = selector => document.querySelector(selector);
const nativeTools = new Set(["run", "check", "fmt", "fix", "test"]);

export function commandOutput(result) {
  const stderr = String(result.stderr || "").split("\n")
    .filter(line => !(line.trim().startsWith('{"trace_id":') && line.trim().endsWith("}")))
    .join("\n").trim();
  return [result.stdout, stderr].filter(Boolean).join("\n");
}

export function runTarget(project, file) {
  if (project?.run_targets?.[file]) return project.run_targets[file];
  const folder = file.slice(0, file.lastIndexOf("/"));
  return file.includes("/") ? project?.run_targets?.[folder] : project?.run_targets?.["."];
}

function options(state, extra) {
  return {
    fileName: state.activeFile,
    files: state.files,
    revision: state.revision,
    level: Number(element("#level").value || 2),
    tier: element("#tier").value,
    coverage: Boolean(extra.coverage),
  };
}

function explainJitFailure(result) {
  if (result.exit_code !== 3 || !result.stderr?.startsWith("wasm-lite:")) return false;
  result.stderr = [messages.jitUnsupported, result.stderr].join("\n");
  return true;
}

function executionOptions() {
  return {
    args: element("#args").value.trim().split(/\s+/).filter(Boolean),
    failStage: element("#fail-stage").value.trim(),
    trace: element("#trace").checked,
    treeShake: element("#tree-shake").checked,
  };
}

function nativePayload(cmd, opts, source) {
  const payload = { source, file_name: opts.fileName, files: opts.files, level: opts.level };
  if (cmd === "run") {
    const {args, failStage, trace} = executionOptions();
    return {...payload, vm: true, args, fail_stage: failStage, trace};
  }
  if (cmd === "test") return {...payload, tier: opts.tier, coverage: opts.coverage};
  return nativeTools.has(cmd) ? payload : {...payload, tool: cmd};
}

export function createCommandRunner({state, fileUri, postNativeApi, renderFileTree, showPanel}) {
  function current(opts) {
    return opts.files === state.files && opts.revision === state.revision;
  }

  function syncWrittenFiles(written) {
    if (!written) return;
    for (const [name, content] of Object.entries(written)) {
      state.files[name] = content;
      state.generatedFiles.add(name);
      state.models.get(fileUri(name))?.setValue(content);
    }
    renderFileTree();
  }

  function applyEdits(cmd, file, result, changed) {
    const model = state.models.get(fileUri(file));
    if (cmd === "fmt" && !result.canonical && result.formatted !== undefined) model?.setValue(result.formatted);
    if (cmd === "fix" && changed && result.patched !== undefined) model?.setValue(result.patched);
  }

  async function nativeCommand(cmd, opts, source) {
    const start = performance.now();
    const tool = nativeTools.has(cmd) ? cmd : "tool";
    const res = await postNativeApi(`/api/${tool}`, nativePayload(cmd, opts, source));
    if (!current(opts)) return;
    let label = cmd;
    let details = messages.nativeExit(res.exit_code);
    let output = commandOutput(res);
    if (cmd === "run") {
      details = messages.nativeRunStats(Math.round(performance.now() - start), res.exit_code);
      label = `run --vm --level ${opts.level}`;
      syncWrittenFiles(res.written_files);
    } else if (cmd === "check") label = "check --json";
    else if (cmd === "test" && opts.coverage) label = "test --coverage";
    else if (cmd === "fmt") output = [messages.formatStatus(res.canonical), res.stderr].filter(Boolean).join("\n");
    else if (tool === "tool") output = [res.stdout, res.stderr].filter(Boolean).join("\n");
    applyEdits(cmd, opts.fileName, res, res.changed);
    const fallback = cmd === "fix" ? messages.noFixes : messages.noOutput;
    appendOutput(messages.commandHeader(label, opts.fileName, details), output || fallback, res.exit_code === 0 ? "" : "err");
  }

  function offerVmRun(fileName) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = messages.runVm;
    button.onclick = () => {
      if (state.activeFile !== fileName) return;
      const engine = element("#engine");
      engine.value = "vm";
      engine.dispatchEvent(new Event("change"));
      element('#toolbar button[data-cmd="run"]').click();
    };
    element("#output").appendChild(button);
  }

  async function browserRun(engine, opts, source) {
    const {fileName, files, level} = opts;
    const jit = engine === "jit";
    const options = jit
      ? {fileName, files, level, treeShake: element("#tree-shake").checked, optimize: element("#optimize").checked}
      : {fileName, files, level, ...executionOptions()};
    const res = await runInWorker(jit ? "jit" : "vm", {source, options});
    if (!current(opts)) return;
    if (jit) element("#wat-view").textContent = res.wat || res.stderr || messages.noWat;
    else {
      syncWrittenFiles(res.written_files);
      renderOtelSpans(res.otel_spans || []);
    }
    const unsupported = jit && explainJitFailure(res);
    const label = jit ? "run --backend wasm-lite" : `run --vm --level ${level}`;
    const details = jit ? messages.jitStats(res) : messages.vmStats(res);
    const style = res.exit_code === 0 ? (jit ? "ok" : "") : "err";
    appendOutput(messages.commandHeader(label, fileName, details), commandOutput(res) || messages.noOutput, style);
    if (unsupported) offerVmRun(state.activeFile);
  }

  async function browserTool(cmd, opts, source) {
    const res = await runInWorker("tool", {cmd, source, options: opts});
    if (!current(opts)) return;
    applyEdits(cmd, opts.fileName, res, res.count > 0);
    const code = res.exit_code ?? 0;
    const label = cmd === "test"
      ? `test --level ${opts.level}${opts.coverage ? " --coverage" : ""}`
      : (opts.coverage ? "test --coverage" : cmd);
    appendOutput(messages.commandHeader(label, opts.fileName, `exit ${code}`), res.output || messages.noOutput, code === 0 ? "" : "err");
  }

  function showOutputIfIdle() {
    const active = document.querySelector("#bottom .ptabs button.on")?.dataset?.panel;
    if (active !== "otel" && active !== "wat" && active !== "problems") showPanel("output");
  }

  function commandOptions(cmd, extra) {
    const opts = options(state, extra);
    if (cmd === "run" && !state.nativeApi && opts.fileName.endsWith(".prpl")) {
      opts.fileName = runTarget(state.currentProject, opts.fileName)?.entry ?? opts.fileName;
    }
    return opts;
  }

  return async function runCommand(cmd, extra = {}) {
    if (cmd === "ast") return showPanel("ast");
    if (document.body.classList.contains("busy")) return;
    if (!state.activeFile) return;
    const opts = commandOptions(cmd, extra);
    const source = state.files[opts.fileName] || "";
    const engine = element("#engine").value;
    const native = engine === "native" && state.nativeApi;
    const stop = element("#stop-btn");
    document.body.classList.add("busy");
    if (stop) stop.hidden = native;
    try {
      if (native) await nativeCommand(cmd, opts, source);
      else if (cmd === "run") await browserRun(engine, opts, source);
      else await browserTool(cmd, opts, source);
      showOutputIfIdle();
    } catch (error) {
      if (current(opts)) {
        appendOutput(messages.commandHeader(cmd, opts.fileName, "error"), messages.commandFailure(error), "err");
        showPanel("output");
      }
    } finally {
      document.body.classList.remove("busy");
      if (stop) stop.hidden = true;
    }
  };
}
