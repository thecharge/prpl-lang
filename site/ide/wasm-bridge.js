// Real Rust-WASM bridge wrapping compiled `prpl_wasm_web.wasm`:
// - Tier-0 Rust VM (`prpl_run_vm`)
// - Browser WASM-JIT (`prpl_compile_wasm_lite` -> `WebAssembly.compile` + `instantiate`)
// - Full PRPL CLI tools (`test`, `check`, `fix`, `fmt`, `mutate`, `shake`, `sec`, `profile`, `ast`)
// - Stateful JSON-RPC 2.0 Rust LSP (`PrplWasmLsp`)
// - Non-blocking Web Worker runner + Stop cancellation (`Task 15.5`)
import { messages } from "./messages.js";
import init, {
  PrplWasmLsp,
  prpl_project_ast,
  prpl_check,
  prpl_compile_wasm_lite,
  prpl_fix,
  prpl_fmt,
  prpl_mutate,
  prpl_profile,
  prpl_prove,
  prpl_run_vm_with_flags,
  prpl_sec,
  prpl_project_shake,
  prpl_test_vm,
} from "./pkg/prpl_wasm_web.js";

let initialized = false;
let activeWorker = null;
let workerReqId = 0;
const workerPending = new Map();

export async function initPrplWasm(wasmInput) {
  if (initialized) {
    return true;
  }
  await init(wasmInput !== undefined ? { module_or_path: wasmInput } : undefined);
  initialized = true;
  return false;
}

export function runPrplVm(
  source,
  {
    fileName = "main.prpl",
    level = 2,
    files = {},
    args = [],
    stdin = [],
    environment = {},
    failStage = "",
    trace = false,
    treeShake = false,
  } = {},
) {
  const t0 = performance.now();
  try {
    const res = JSON.parse(
      prpl_run_vm_with_flags(
        source,
        fileName,
        Number(level),
        JSON.stringify(files),
        JSON.stringify({args, stdin, environment}),
        failStage,
        Number(Boolean(trace)) | (Number(Boolean(treeShake)) << 1),
      ),
    );
    res.elapsedMs = Number((performance.now() - t0).toFixed(2));
    res.engine = "Rust Tier-0 VM (WASM)";
    return res;
  } catch (err) {
    return {
      exit_code: 2,
      stdout: "",
      stderr: messages.vmTrap(err),
      diagnostics: [],
      written_files: {},
      steps: 0,
      bytes: 0,
      peak_bytes: 0,
      elapsedMs: Number((performance.now() - t0).toFixed(2)),
      engine: "Rust Tier-0 VM (WASM)",
    };
  }
}

export async function runPrplWasmJit(
  source,
  { fileName = "main.prpl", level = 2, files = {}, treeShake = false, optimize = false } = {},
) {
  const tCompile0 = performance.now();
  const compiled = JSON.parse(
    prpl_compile_wasm_lite(source, fileName, Number(level), JSON.stringify(files), treeShake, optimize),
  );
  const compileMs = Number((performance.now() - tCompile0).toFixed(2));
  if (!compiled.ok) {
    return {
      exit_code: 3,
      stdout: "",
      stderr: compiled.error,
      diagnostics: compiled.diagnostics,
      wat: "",
      wasmSize: 0,
      compileMs,
      elapsedMs: compileMs,
      engine: "Browser WASM-JIT (WebAssembly.compile)",
    };
  }

  const wasmBytes = new Uint8Array(compiled.wasm_bytes);
  let stdout = "";
  let stderr = "";
  let exitCode = 0;
  let memory = null;
  const decoder = new TextDecoder();
  const tExec0 = performance.now();
  try {
    const mod = await WebAssembly.compile(wasmBytes);
    const inst = await WebAssembly.instantiate(mod, {
      env: {
        print_i64: (v) => {
          stdout += v.toString();
        },
        print_str: (ptr, len) => {
          stdout += decoder.decode(new Uint8Array(memory.buffer, ptr, len));
        },
        print_nl: () => {
          stdout += "\n";
        },
      },
    });
    memory = inst.exports.memory;
    try {
      const status = inst.exports.main();
      exitCode = BigInt.asIntN(32, status) === status ? Number(status) : 1;
    } catch (trap) {
      exitCode = 2;
      const fuel = inst.exports.fuel;
      if (fuel && BigInt(fuel.value) <= 0n) {
        stderr = messages.fuelExhausted;
      } else {
        stderr = messages.jitTrap(trap);
      }
    }
  } catch (err) {
    exitCode = 2;
    stderr = messages.jitError(err);
  }
  const execMs = Number((performance.now() - tExec0).toFixed(2));
  return {
    exit_code: exitCode,
    stdout,
    stderr,
    diagnostics: compiled.diagnostics,
    wat: compiled.wat,
    wasmSize: wasmBytes.length,
    compileMs,
    elapsedMs: execMs,
    engine: "Browser WASM-JIT (WebAssembly.compile)",
  };
}

const wasmTools = new Map([
  ["check", prpl_check],
  ["fix", prpl_fix],
  ["fmt", prpl_fmt],
  ["ast", prpl_project_ast],
  ["sec", prpl_sec],
  ["shake", (src, file, _level, files) => prpl_project_shake(src, file, files)],
  ["profile", (src, file, _level, files) => prpl_profile(src, file, files)],
  ["test", (src, file, level, files, tier, coverage) => prpl_test_vm(src, file, tier, coverage, files, level)],
  ["mutate", (src, file, _level, files) => prpl_mutate(src, file, files)],
  ["prove", (src, file, _level, files) => prpl_prove(src, file, files)],
]);

function normalizeToolResult(cmd, res, lvl, coverage) {
  if (cmd === "test") {
    res.level = lvl;
    const emptyCov = coverage && res.exit_code === 0
      && typeof res.output === "string"
      && /coverage:\s*0\s+of\s+0\s+statements ran/.test(res.output);
    if (emptyCov) {
      res.exit_code = 1;
      res.empty_population = true;
    }
  }
  if (cmd === "mutate" && res.exit_code === 0 && Number(res.total ?? 0) === 0) {
    res.exit_code = 1;
    res.empty_population = true;
    if (typeof res.output === "string" && !res.output.includes("not measured")) {
      res.output += messages.emptyMutationPopulation;
    }
  }
  return res;
}

export function runPrplTool(
  cmd,
  source,
  { fileName = "main.prpl", level = 2, files = {}, tier = "", coverage = false } = {},
) {
  const lvl = Number(level);
  const filesJson = JSON.stringify(files || {});
  try {
    const run = wasmTools.get(cmd);
    if (!run) return { exit_code: 3, output: messages.unknownCommand(cmd) };
    const res = JSON.parse(run(source, fileName, lvl, filesJson, tier, Boolean(coverage)));
    return normalizeToolResult(cmd, res, lvl, Boolean(coverage));
  } catch (err) {
    return {
      exit_code: 2,
      output: messages.toolTrap(cmd, err),
    };
  }
}

function getOrSpawnWorker() {
  if (activeWorker) return activeWorker;
  const worker = new Worker(new URL("./prpl-worker.js", import.meta.url), {
    type: "module",
  });
  worker.onmessage = (ev) => {
    const { id, ok, result, error } = ev.data || {};
    const entry = workerPending.get(id);
    if (!entry) return;
    workerPending.delete(id);
    clearTimeout(entry.timer);
    if (ok) entry.resolve(result);
    else entry.reject(new Error(error || "Worker error"));
  };
  worker.onerror = (ev) => {
    const msg = ev && ev.message ? ev.message : "Worker crashed";
    stopPrplWorker(msg);
  };
  activeWorker = worker;
  return worker;
}

export function stopPrplWorker(reason = "Execution stopped by user.") {
  if (activeWorker) {
    activeWorker.terminate();
    activeWorker = null;
  }
  for (const [, entry] of workerPending) {
    clearTimeout(entry.timer);
    entry.resolve({
      exit_code: 124,
      stdout: "",
      stderr: `${reason}\n`,
      output: `${reason}\n`,
      diagnostics: [],
      written_files: {},
      steps: 0,
      bytes: 0,
      peak_bytes: 0,
      elapsedMs: 0,
      wasmSize: 0,
      compileMs: 0,
      wat: "",
    });
  }
  workerPending.clear();
}

export function cancelWorkerRequests(cancelKey) {
  if (!cancelKey) return 0;
  let cancelled = 0;
  for (const [id, entry] of workerPending.entries()) {
    if (entry.cancelKey !== cancelKey) continue;
    workerPending.delete(id);
    clearTimeout(entry.timer);
    cancelled++;
    entry.resolve({
      cancelled: true,
      exit_code: 124,
      stdout: "",
      stderr: "",
      output: "",
      diagnostics: [],
      written_files: {},
      steps: 0,
      bytes: 0,
      peak_bytes: 0,
      elapsedMs: 0,
      wasmSize: 0,
      compileMs: 0,
      wat: "",
    });
  }
  return cancelled;
}

export async function runInWorker(kind, payload, timeoutMs = 15000, cancelKey = null) {
  if (typeof Worker === "undefined") {
    if (kind === "vm") return runPrplVm(payload.source, payload.options || {});
    if (kind === "jit") return runPrplWasmJit(payload.source, payload.options || {});
    return runPrplTool(payload.cmd, payload.source, payload.options || {});
  }
  if (cancelKey) cancelWorkerRequests(cancelKey);
  const worker = getOrSpawnWorker();
  const id = ++workerReqId;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      if (!workerPending.has(id)) return;
      stopPrplWorker(`Execution timed out after ${Math.round(timeoutMs / 1000)}s (F006).`);
    }, timeoutMs);
    workerPending.set(id, { resolve, reject, timer, cancelKey });
    worker.postMessage({ id, kind, payload });
  });
}

export class WasmLspClient {
  constructor(kbJson = null, level = 2, onNotification = () => {}) {
    this.server = new PrplWasmLsp(kbJson);
    this.nextId = 0;
    this.versions = new Map();
    this.onNotification = onNotification;
    this.request("initialize", {
      processId: null,
      rootUri: "file:///workspace",
      capabilities: {},
      initializationOptions: { level: Number(level) },
    });
  }

  _dispatch(msg) {
    const outgoing = JSON.parse(this.server.handle_jsonrpc(JSON.stringify(msg)));
    let reply = null;
    for (const item of outgoing) {
      if (item.id !== undefined) {
        reply = item.result;
      } else {
        this.onNotification(item.method, item.params);
      }
    }
    return reply;
  }

  request(method, params) {
    const id = ++this.nextId;
    return this._dispatch({ jsonrpc: "2.0", id, method, params });
  }

  notify(method, params) {
    this._dispatch({ jsonrpc: "2.0", method, params });
  }

  didOpen(uri, text) {
    this.versions.set(uri, 1);
    this.notify("textDocument/didOpen", {
      textDocument: { uri, languageId: "prpl", version: 1, text },
    });
  }

  didChange(uri, text) {
    const v = (this.versions.get(uri) || 0) + 1;
    this.versions.set(uri, v);
    this.notify("textDocument/didChange", {
      textDocument: { uri, version: v },
      contentChanges: [{ text }],
    });
  }

  didClose(uri) {
    this.versions.delete(uri);
    this.notify("textDocument/didClose", {
      textDocument: { uri },
    });
  }

  setLevel(level) {
    this.notify("workspace/didChangeConfiguration", {
      settings: { level: Number(level) },
    });
  }
}
