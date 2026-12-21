import {designArgs} from "../examples/event_horizon/orbit.mjs";
import init, {prpl_run_vm_with_flags,prpl_compile_wasm_lite} from "../ide/pkg/prpl_wasm_web.js";

const ready = init();
function execute(source, args) {
  const flags = JSON.stringify({args, stdin: [], environment: {}});
  const result = JSON.parse(prpl_run_vm_with_flags(source, "main.prpl", 2, "{}", flags, "", 0));
  if (result.exit_code !== 0) throw new Error(result.stderr || "PRPL stopped.");
  return result;
}

async function designTokens(design) {
  const response = await fetch(new URL("../examples/design_tokens_tui/main.prpl", import.meta.url));
  if (!response.ok) throw new Error("Cannot load PRPL design system.");
  return JSON.parse(execute(await response.text(), designArgs(design)).stdout).tokens;
}

self.onmessage = async ({data: {source, args, design, jit}}) => {
  try {
    await ready;
    const tokens = design ? await designTokens(design) : undefined;
    const start = performance.now();
    if (jit) {
      const build = JSON.parse(prpl_compile_wasm_lite(source,"main.prpl",2,"{}",false,false));
      if (!build.ok) throw Error(build.error);
      const answer = new Uint8Array(build.wasm_bytes);
      self.postMessage({answer,ms:Math.round(performance.now()-start)},[answer.buffer]);
      return;
    }
    const result = execute(source, args);
    const answer = JSON.parse(result.stdout);
    self.postMessage({answer, tokens, steps: result.steps, peak: result.peak_bytes, ms: Math.round(performance.now() - start)});
  } catch (error) {
    self.postMessage({error: String(error)});
  }
};
