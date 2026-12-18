// Run the candidate's standalone LLVM artifacts outside the IDE's virtual machine.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { sources } from "./builtin_cases.mjs";

const compiler = process.argv[2];
assert.ok(compiler);
const image = execFileSync("docker/toolchain-image", {encoding:"utf8"}).trim();
const work = mkdtempSync(join(tmpdir(), "prpl-wasm-"));
const browser = [];

function compile(entry, triple, reject) {
  const wasm = join(work, entry.name + triple + ".wasm");
  const file = join(work, entry.name + ".prpl");
  writeFileSync(file, entry.source);
  const flags = triple === "wasm32-wasip2" && entry.hosted ? ["--allow-fs"] : [];
  const result = spawnSync(compiler, ["build", "--level", "3", file, "--target", triple, "-o", wasm, ...flags],
    { timeout: 60000, encoding:"utf8", env:{...process.env, PRPL_NO_CACHE:"1"} });
  assert.equal(result.status, reject ? 3 : 0, entry.name + ": " + result.stderr);
  if (reject) assert.match(result.stderr, /E015/);
  return wasm;
}

function checkWasi(entry, expected) {
  const wasm = compile(entry, "wasm32-wasip2", false);
  const {files, environment, stdin} = entry.options;
  const [output, data] = Object.entries(entry.written)[0] ?? ["", ""];
  const result = spawnSync("docker", [
    "run", "--rm", "-i", "--network=none", image, "sh", "-ec",
    'cd "$(mktemp -d)"\n' +
    'cat >program.wasm\n' +
    'if [ "$1" = yes ]; then printf %s "$2" >input.txt; fi\n' +
    'printf %s "$3" | wasmtime --dir . --env "$4" program.wasm\n' +
    'if [ -n "$5" ]; then printf %s "$6" | cmp - "$5"; fi',
    "builtin", "input.txt" in files ? "yes" : "no", files["input.txt"] ?? "",
    stdin.map(line => line + "\n").join(""), "PRPL_EXAMPLE=" + (environment.PRPL_EXAMPLE ?? ""), output, data,
  ], { input:readFileSync(wasm), encoding:"utf8", timeout:30000 });
  assert.equal(result.status, 0, entry.name + ": " + result.stderr);
  assert.equal(result.stdout, expected, entry.name);
  assert.equal(result.stderr, "", entry.name);
}

try {
  for (const entry of sources) {
    const expected = entry.proof ? "" : entry.expected;
    checkWasi(entry, expected);
    const wasm = compile(entry, "wasm32-unknown-unknown", entry.hosted);
    if (!entry.hosted) browser.push({name:entry.name, wasm, expected_exit:0, expected_stdout:expected});
  }
  const manifest = join(work, "browser.json");
  writeFileSync(manifest, JSON.stringify(browser));
  execFileSync(process.execPath, ["scripts/verify_wasm_browser.mjs", manifest], {stdio:"inherit"});
  console.log(sources.length + " WASI cases passed. " + (sources.length - browser.length) + " host calls rejected by freestanding WASM.");
} finally {
  rmSync(work, {recursive:true, force:true});
}
