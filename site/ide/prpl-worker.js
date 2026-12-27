// Dedicated Web Worker for non-blocking PRPL VM, WASM-JIT, and tool execution (`Task 15.5`).
// Terminating this worker immediately aborts infinite loops with zero UI thread freeze.
import { messages } from "./messages.js";
import {
  initPrplWasm,
  runPrplTool,
  runPrplVm,
  runPrplWasmJit,
} from "./wasm-bridge.js";

let readyPromise = null;

async function ensureInit() {
  if (!readyPromise) {
    readyPromise = initPrplWasm().catch(error => {
      readyPromise = null;
      throw error;
    });
  }
  await readyPromise;
}

self.onmessage = async (ev) => {
  const { id, kind, payload } = ev.data || {};
  try {
    await ensureInit();
    let result;
    if (kind === "vm") {
      result = runPrplVm(payload.source, payload.options || {});
    } else if (kind === "jit") {
      result = await runPrplWasmJit(payload.source, payload.options || {});
    } else if (kind === "tool") {
      result = runPrplTool(payload.cmd, payload.source, payload.options || {});
    } else {
      throw new Error(messages.unknownWorkerRequest(kind));
    }
    self.postMessage({ id, ok: true, result });
  } catch (err) {
    self.postMessage({
      id,
      ok: false,
      error: err && err.message ? err.message : String(err),
    });
  }
};
