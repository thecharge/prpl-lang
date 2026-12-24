// Exercise the WebAssembly exports used by project inspection and execution.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const pkg = process.argv[2] ? pathToFileURL(resolve(process.argv[2]) + "/") : new URL("./pkg/", import.meta.url);
const compiler = await import(new URL("prpl_wasm_web.js", pkg));
compiler.initSync({ module: await readFile(new URL("prpl_wasm_web_bg.wasm", pkg)) });

const rules = grant => '[capabilities]\nfs = "' + grant + '"\n';
const read = "let data = `input` |> read\nprint(is_ok(data))\n";
const imported = "use `store`\nprint(store.value())\n";
const manifest = "app/pkg.toml";
const input = (source, files) => [source, "app/main.prpl", 2, JSON.stringify(files)];
const run = args => JSON.parse(compiler.prpl_run_vm(...args, "[]", "", false));

function project(root, grant) {
  return {
    ...root,
    [manifest]: rules("read") + '[dependencies]\nstore = { path = "../store", capabilities = { fs = "' + grant + '" } }\n',
    "store/pkg.toml": rules("read"),
    "store/lib.prpl": "export fn value(): bool { return is_ok(read(`input`)) }\n",
    input: "x",
  };
}

function reject(code, source, files = {}) {
  const args = input(source, files);
  const check = JSON.parse(compiler.prpl_check(...args));
  const build = JSON.parse(compiler.prpl_compile_wasm_lite(...args, true, true));
  assert.equal(check.exit_code, 3, check.output);
  assert.equal(build.ok, false, build.error);
  for (const result of [check, build]) {
    assert(result.diagnostics.some(d => d.code === code), JSON.stringify(result.diagnostics));
  }
  const vm = run(args);
  assert.equal(vm.exit_code, 3, vm.stderr);
  assert.equal(vm.stdout, "");
  assert(vm.diagnostics.some(d => d.code === code), JSON.stringify(vm.diagnostics));
}

function recover(source, files = {}) {
  const vm = run(input(source, files));
  assert.equal(vm.exit_code, 0, vm.stderr);
  assert.equal(vm.stdout, "true\n");
}

for (const root of [{}, { "pkg.toml": '[workspace]\nmembers = ["app", "store"]\n' }]) {
  const valid = project(root, "read");
  reject("E015", imported, project(root, "none"));
  reject("E002", imported, { ...valid, "store/lib.prpl": "fn value(): bool { return true }\n" });
  reject("E050", imported, { ...valid, "store/pkg.toml": "[capabilities]\nfs = true\n" });
  recover(imported, valid);
}

reject("E015", read, { [manifest]: rules("none") });
reject("E050", read, { [manifest]: "[capabilities]\nfs = true\n" });
reject("E050", read, { [manifest]: "[capabilities\nfs =\n" });
recover(read, { [manifest]: rules("read"), input: "x" });
reject("E016", "use `std/db`\nlet q = env(`SAMPLE`) or `x`\nlet _ = db.query(`fixture`, q.upper()) or exit `failed`\n");
reject("E005", "print([`1`, `x`].map(s => s as int).sum())\n");
recover("print([`1`, `x`].map(s => (s as int) or 0).sum() == 1)\n");
recover("type Row = { samples: int(1,5)[2,2] }\nlet bad = {samples:[[1,2],[5,6]]} as Row\n" +
  "if bad is ValidationError { print(bad.path == `samples[1][1]`) }\n");

const dynamic = await readFile(new URL("../tests/wasm/reduction_fault.prpl", import.meta.url), "utf8");
assert.equal(dynamic.split("xs.sum()").length, 2);
for (const operation of ["xs.sum()", "sum(xs)", "mean(xs)"]) {
  const fault = run(input(dynamic.replace("xs.sum()", operation), {}));
  assert.equal(fault.exit_code, 2, operation);
  assert.equal(fault.stdout, "", operation);
  assert.equal(fault.stderr, "F003: expected numbers with matching physical units in reduction (line 3)\n");
}

const event = run(input("use `std/log`\nlet fields = {child:[{token:`fixture`, age:7}]}\n" +
  "let _ = log.info(`event`, fields)\n", {}));
assert.equal(event.exit_code, 0, event.stderr);
assert.deepEqual(JSON.parse(event.stdout.trim()).child, [{ token: "[REDACTED]", age: 7 }]);
console.log("WebAssembly policy, recovery, validation and redaction checks passed.");
