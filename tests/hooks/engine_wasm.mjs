import { readFileSync } from "node:fs";

const { instance, module } = await WebAssembly.instantiate(readFileSync(process.argv[2]), {});
if (WebAssembly.Module.imports(module).length) throw Error("unexpected WASM import");
const e = instance.exports;
let code;
try {
  code = e.prpl_main();
} catch (error) {
  if (!(error instanceof WebAssembly.RuntimeError) || !e.prpl_exit_code()) throw error;
  code = e.prpl_exit_code();
}
for (const name of ["stdout", "stderr"]) {
  const offset = e["prpl_" + name + "_ptr"]();
  const length = e["prpl_" + name + "_len"]();
  process[name].write(new Uint8Array(e.memory.buffer, offset, length));
}
process.exitCode = code;
