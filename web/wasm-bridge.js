// Real Rust-WASM bridge wrapping compiled `prpl_wasm_web.wasm`:
// - Tier-0 Rust VM (`prpl_run_vm`)
// - Browser WASM-JIT (`prpl_compile_wasm_lite` -> `WebAssembly.compile` + `instantiate`)
// - Full PRPL CLI tools (`test`, `check`, `fix`, `fmt`, `mutate`, `shake`, `sec`, `profile`, `ast`)
// - Stateful JSON-RPC 2.0 Rust LSP (`PrplWasmLsp`)
import init, {
  PrplWasmLsp,
  prpl_ast,
  prpl_check,
  prpl_compile_wasm_lite,
  prpl_fix,
  prpl_fmt,
  prpl_mutate,
  prpl_profile,
  prpl_run_vm,
  prpl_sec,
  prpl_shake,
  prpl_test_vm,
} from "./pkg/prpl_wasm_web.js";

let initialized = false;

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
  } = {},
) {
  const t0 = performance.now();
  const res = JSON.parse(
    prpl_run_vm(
      source,
      fileName,
      Number(level),
      JSON.stringify(files),
      JSON.stringify(args),
      failStage,
      Boolean(trace),
    ),
  );
  res.elapsedMs = Number((performance.now() - t0).toFixed(2));
  res.engine = "Rust Tier-0 VM (WASM)";
  return res;
}

export async function runPrplWasmJit(source, { fileName = "main.prpl", level = 2 } = {}) {
  const tCompile0 = performance.now();
  const compiled = JSON.parse(prpl_compile_wasm_lite(source, fileName, Number(level)));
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
  let memory = null;
  const decoder = new TextDecoder();
  const tExec0 = performance.now();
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
  inst.exports.main();
  const execMs = Number((performance.now() - tExec0).toFixed(2));
  return {
    exit_code: 0,
    stdout,
    stderr: "",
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
  switch (cmd) {
    case "check":
      return JSON.parse(prpl_check(source, fileName, lvl));
    case "fix":
      return JSON.parse(prpl_fix(source, fileName, lvl));
    case "fmt":
      return JSON.parse(prpl_fmt(source));
    case "ast":
      return JSON.parse(prpl_ast(source, fileName, lvl));
    case "sec":
      return JSON.parse(prpl_sec(source, fileName));
    case "shake":
      return JSON.parse(prpl_shake(source, fileName));
    case "profile":
      return JSON.parse(prpl_profile(source, fileName, JSON.stringify(files)));
    case "test":
      return JSON.parse(prpl_test_vm(source, fileName, tier, Boolean(coverage)));
    case "mutate":
      return JSON.parse(prpl_mutate(source, fileName));
    default:
      return { exit_code: 3, output: `Unknown command: ${cmd}\n` };
  }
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
    const v = this.versions.get(uri) + 1;
    this.versions.set(uri, v);
    this.notify("textDocument/didChange", {
      textDocument: { uri, version: v },
      contentChanges: [{ text }],
    });
  }

  setLevel(level) {
    this.notify("workspace/didChangeConfiguration", {
      settings: { level: Number(level) },
    });
  }
}
