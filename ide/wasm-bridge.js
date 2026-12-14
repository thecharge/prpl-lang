// Real Rust-WASM bridge wrapping compiled `prpl_wasm_web.wasm`:
// - Tier-0 Rust VM (`prpl_run_vm`)
// - Browser WASM-JIT (`prpl_compile_wasm_lite` -> `WebAssembly.compile` + `instantiate`)
// - Full PRPL CLI tools (`test`, `check`, `fix`, `fmt`, `mutate`, `shake`, `sec`, `profile`, `ast`)
// - Stateful JSON-RPC 2.0 Rust LSP (`PrplWasmLsp`)
// - Non-blocking Web Worker runner + Stop cancellation (`Task 15.5`)
import init, {
  PrplWasmLsp,
  prpl_ast,
  prpl_check,
  prpl_compile_wasm_lite,
  prpl_fix,
  prpl_fmt,
  prpl_mutate,
  prpl_profile,
  prpl_prove,
  prpl_run_vm_with_flags,
  prpl_sec,
  prpl_shake,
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
        JSON.stringify(args),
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
      stderr: `WASM VM trap: ${err && err.message ? err.message : String(err)}\n`,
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
      inst.exports.main();
    } catch (trap) {
      exitCode = 2;
      const fuel = inst.exports.fuel;
      if (fuel && BigInt(fuel.value) <= 0n) {
        stderr = "F006: execution step/fuel limit exceeded (infinite loop trapped)\n";
      } else {
        stderr = `F002/Trap: ${trap && trap.message ? trap.message : String(trap)}\n`;
      }
    }
  } catch (err) {
    exitCode = 2;
    stderr = `WASM-JIT error: ${err && err.message ? err.message : String(err)}\n`;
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

export function runPrplTool(
  cmd,
  source,
  { fileName = "main.prpl", level = 2, files = {}, tier = "", coverage = false } = {},
) {
  const lvl = Number(level);
  const filesJson = JSON.stringify(files || {});
  try {
    switch (cmd) {
      case "check":
        return JSON.parse(prpl_check(source, fileName, lvl, filesJson));
      case "fix":
        return JSON.parse(prpl_fix(source, fileName, lvl, filesJson));
      case "fmt":
        return JSON.parse(prpl_fmt(source));
      case "ast":
        return JSON.parse(prpl_ast(source, fileName, lvl));
      case "sec":
        return JSON.parse(prpl_sec(source, fileName));
      case "shake":
        return JSON.parse(prpl_shake(source, fileName));
      case "profile":
        return JSON.parse(prpl_profile(source, fileName, filesJson));
      case "test":
        return JSON.parse(prpl_test_vm(source, fileName, tier, Boolean(coverage), filesJson));
      case "mutate":
        return JSON.parse(prpl_mutate(source, fileName, filesJson));
      case "prove":
        return JSON.parse(prpl_prove(source, fileName, filesJson));
      default:
        return { exit_code: 3, output: `Unknown command: ${cmd}\n` };
    }
  } catch (err) {
    return {
      exit_code: 2,
      output: `WASM tool trap (${cmd}): ${err && err.message ? err.message : String(err)}\n`,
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

export async function runInWorker(kind, payload, timeoutMs = 15000) {
  if (typeof Worker === "undefined") {
    if (kind === "vm") return runPrplVm(payload.source, payload.options || {});
    if (kind === "jit") return runPrplWasmJit(payload.source, payload.options || {});
    return runPrplTool(payload.cmd, payload.source, payload.options || {});
  }
  const worker = getOrSpawnWorker();
  const id = ++workerReqId;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      if (!workerPending.has(id)) return;
      stopPrplWorker(`Execution timed out after ${Math.round(timeoutMs / 1000)}s (F006).`);
    }, timeoutMs);
    workerPending.set(id, { resolve, reject, timer });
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
