import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runTarget } from "./commands.js";
import { messages } from "./messages.js";
import { decodeShareHash, encodeShareProject, encodeShareSnippet } from "./share.js";
import {
  WasmLspClient,
  cancelWorkerRequests,
  initPrplWasm,
  runPrplTool,
  runPrplVm,
  runPrplWasmJit,
} from "./wasm-bridge.js";

const HERE = path.dirname(fileURLToPath(import.meta.url));
function locateRepoRoot(start) {
  let dir = start;
  for (let i = 0; i < 6; i += 1) {
    if (fs.existsSync(path.join(dir, "VERSION")) && fs.existsSync(path.join(dir, "assets"))) {
      return dir;
    }
    const parent = path.dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return path.join(start, "..");
}
const REPO_ROOT = locateRepoRoot(HERE);
const ASSETS = path.join(REPO_ROOT, "assets", "prpl", "web");
const loadPrpl = name => fs.readFileSync(path.join(ASSETS, name), "utf8");
const WASM_BYTES = fs.readFileSync(path.join(HERE, "pkg", "prpl_wasm_web_bg.wasm"));
const PROJECTS = JSON.parse(fs.readFileSync(path.join(HERE, "projects.json"), "utf8"));
const DOCS = JSON.parse(fs.readFileSync(path.join(HERE, "docs_data.json"), "utf8"));

const firstInit = await initPrplWasm(WASM_BYTES);

test("recursive calls hit a VM fault and the same instance runs again", () => {
  const downTemplate = loadPrpl("recursive_down.prpl").trimEnd();
  for (const n of [63, 64, 10000, 1]) {
    const outcome = runPrplVm(downTemplate.replace("N_VAL", String(n)), {level: 2});
    assert.equal(outcome.exit_code, n < 64 ? 0 : 2);
    assert.equal(outcome.stdout, n < 64 ? `${n + 7}\n` : "");
    assert.equal(outcome.stderr, n < 64 ? "" : "F008: VM call depth limit exceeded (line 3)\n");
  }
});

test("IDE errors identify the failed operation and preserve its details", () => {
  assert.equal(messages.nativeRequestFailed("/run", 503), "Native API /run failed with HTTP 503");
  assert.equal(messages.nativeRequestFailed("/check", 404), "Native API /check failed with HTTP 404");
  assert.equal(messages.unknownWorkerRequest("lint"), "Unknown worker request kind: lint");
  assert.equal(messages.commandFailure(new Error("offline")), "Command failed. Retry after checking the connection. offline");
});

test("IDE empty states and controls retain their accessible text", () => {
  assert.equal(messages.noProblems, "No problems in this file.");
  assert.equal(messages.noSpans, "No OpenTelemetry spans captured for this run.");
  assert.equal(messages.tryInEditor, "Try in Editor");
  assert.equal(messages.nativeRuntime, "Native prpl (Docker)");
});

test("initPrplWasm initializes once and returns cached=true on subsequent calls", async () => {
  assert.equal(firstInit, false);
  const secondInit = await initPrplWasm(WASM_BYTES);
  assert.equal(secondInit, true);

  const r = runPrplVm(loadPrpl("main_args_len.prpl"));
  assert.equal(r.exit_code, 0);
  assert.equal(r.stdout, "0\n");
  assert.equal(r.engine, "Rust Tier-0 VM (WASM)");
  assert.ok(r.elapsedMs >= 0 && r.elapsedMs < 5000);

  // Default fileName ("main.prpl") appears in diagnostics when omitted
  const bad = runPrplVm("let x = 1\nx = 2\n");
  assert.equal(bad.exit_code, 3);
  assert.ok(bad.stderr.includes("main.prpl"));
});

test("WASM security checks recognize an exact-length service key and a private key header", () => {
  const marker = ["-----BEGIN ", "ENCRYPTED PRIVATE KEY", "-----"].join("");
  for (const sample of [marker, "sk-" + "a".repeat(20)]) {
    const result = runPrplTool("sec", 'print(`' + sample + '`)');
    assert.equal(result.exit_code, 1);
    assert.deepEqual(result.findings.map(({ code, line }) => [code, line]), [["E035", 1]]);
  }
  assert.equal(runPrplTool("sec", 'print(`-----BEGIN PUBLIC KEY-----`)').exit_code, 0);
});

test("Only backticks delimit PRPL text, including multiline interpolation", () => {
  for (const delimiter of ['"', "'", '"""', "'".repeat(3)]) {
    const result = runPrplVm("print(" + delimiter + "old" + delimiter + ")");
    assert.equal(result.exit_code, 3);
    assert.match(result.stderr, /E001: unsupported quote delimiter/);
  }
  assert.equal(runPrplVm('let n = 7\nprint(`hello\n{n}`)').stdout, "hello\n7\n");
});

test("WASM checks the last Port value after a record spread", () => {
  const define = 'type Listener = { port: int(1, 65535, `choose a port`) }\n';
  const base = "let base = { port: 0 }\n";
  const run = fields => runPrplVm(define + base + "let listener: Listener = { " + fields + " }\nprint(listener.port)\n");
  const invalid = run("...base");
  assert.equal(invalid.exit_code, 2);
  assert.match(invalid.stderr, /F005: port: choose a port \(line 3\)/);
  const repaired = run("...base, port: 65535");
  assert.equal(repaired.exit_code, 0);
  assert.equal(repaired.stdout, "65535\n");
});

test("WASM checks Port fields in recursive records", () => {
  const nodeTemplate = loadPrpl("recursive_node_port.prpl").trimEnd();
  const run = port => runPrplVm(nodeTemplate.replace("PORT_VAL", String(port)));
  const invalid = run(0);
  assert.equal(invalid.exit_code, 2);
  assert.match(invalid.stderr, /F005: next\.port: choose a port \(line 3\)/);
  assert.equal(run(65535).stdout, "65535\n");
});

test("Rust WASM VM runs all real PRPL examples with virtual files", () => {
  const ex = PROJECTS.find((p) => p.id === "examples");
  assert.ok(ex);

  const adults = runPrplVm(ex.files["01_adults.prpl"], {
    fileName: "01_adults.prpl",
    level: 1,
    files: ex.files,
  });
  assert.equal(adults.exit_code, 0);
  assert.ok(adults.stdout.includes("Ada"));
  assert.ok(adults.stdout.includes("adults out of"));

  const hello = runPrplVm(ex.files["00_hello.prpl"], {
    fileName: "00_hello.prpl",
    level: 1,
    files: ex.files,
  });
  assert.equal(hello.exit_code, 0);
  assert.ok(hello.stdout.includes("Hello, PRPL!"));

  const units = runPrplVm(ex.files["11_physical_units.prpl"], {
    fileName: "11_physical_units.prpl",
    level: 2,
    files: ex.files,
  });
  assert.equal(units.exit_code, 0);
  assert.ok(units.stdout.includes("speed=10.0 m/s"));

  const jqProj = PROJECTS.find((p) => p.id === "jq_streaming");
  assert.ok(jqProj);
  const jqRun = runPrplVm(jqProj.files["streaming_jq.prpl"], {
    fileName: "streaming_jq.prpl",
    level: 2,
    files: jqProj.files,
  });
  assert.equal(jqRun.exit_code, 0);
  assert.ok(jqRun.stdout.includes("jq_streaming_hits=3"));
  assert.ok(Array.isArray(jqRun.otel_spans) && jqRun.otel_spans.length >= 2);

  const badSyntax = runPrplVm("let x = 1\nx = 2\n", {
    fileName: "bad.prpl",
    level: 2,
  });
  assert.equal(badSyntax.exit_code, 3);
  assert.ok(badSyntax.stderr.includes("E003"));
});

test("Rust WASM VM forwards cli args, failStage, and trace flags", () => {
  const srcArgs = loadPrpl("main_args_first.prpl");
  const rArgs = runPrplVm(srcArgs, { fileName: "main.prpl", level: 1, args: ["hello"] });
  assert.equal(rArgs.exit_code, 0);
  assert.equal(rArgs.stdout, "hello\n");

  const srcStage = loadPrpl("stage_fetch.prpl");
  const rStageFail = runPrplVm(srcStage, {
    fileName: "s.prpl",
    level: 3,
    failStage: "fetch",
  });
  assert.equal(rStageFail.exit_code, 0);
  assert.equal(rStageFail.stdout, "-1\n");

  const rStageOk = runPrplVm(srcStage, { fileName: "s.prpl", level: 3 });
  assert.equal(rStageOk.exit_code, 0);
  assert.equal(rStageOk.stdout, "1\n");

  const srcTrace = loadPrpl("trace_cap.prpl");
  const rTrace = runPrplVm(srcTrace, { fileName: "t.prpl", level: 2, trace: true });
  assert.equal(rTrace.exit_code, 0);
  assert.ok(rTrace.stderr.includes("round 0 on worker"));
});

test("Browser WASM-JIT matches Tier-0 VM byte-for-byte and handles errors", async () => {
  const src = loadPrpl("fib_10.prpl");
  const vm = runPrplVm(src, { fileName: "fib.prpl", level: 1 });
  const jit = await runPrplWasmJit(src);
  assert.equal(jit.exit_code, 0);
  assert.equal(jit.stdout, vm.stdout);
  assert.equal(jit.stdout, "fib= 55\n");
  assert.equal(jit.stderr, "");
  assert.deepEqual(jit.diagnostics, []);
  assert.ok(jit.wasmSize > 40);
  assert.ok(jit.wat.includes("(module"));
  assert.equal(jit.engine, "Browser WASM-JIT (WebAssembly.compile)");
  assert.ok(jit.compileMs >= 0 && jit.compileMs < 5000);
  assert.ok(jit.elapsedMs >= 0 && jit.elapsedMs < 5000);

  // Level-gated yield generator fails at level 1, succeeds at level 2
  const lvlSrc = loadPrpl("gen_yield_level.prpl");
  const jitL1 = await runPrplWasmJit(lvlSrc, { fileName: "lvl.prpl", level: 1 });
  assert.equal(jitL1.exit_code, 3);
  assert.equal(jitL1.stdout, "");
  assert.equal(jitL1.wat, "");
  assert.equal(jitL1.wasmSize, 0);
  assert.equal(jitL1.engine, "Browser WASM-JIT (WebAssembly.compile)");
  assert.ok(jitL1.stderr.includes("lvl.prpl"));
  assert.ok(jitL1.stderr.includes("E030"));
  assert.ok(jitL1.compileMs >= 0 && jitL1.compileMs < 5000);
  assert.equal(jitL1.elapsedMs, jitL1.compileMs);
  assert.ok(Array.isArray(jitL1.diagnostics) && jitL1.diagnostics.length > 0);

  const jitDefault = await runPrplWasmJit('let x = "bad');
  assert.equal(jitDefault.exit_code, 3);
  assert.ok(jitDefault.stderr.includes("main.prpl"));
});

test("runPrplTool executes every PRPL tool subcommand accurately", () => {
  const good = loadPrpl("tool_dbl_unused.prpl");
  assert.equal(runPrplTool("check", good).exit_code, 0);
  assert.equal(runPrplTool("check", loadPrpl("gen_yield.prpl"), { level: 1 }).exit_code, 3);
  assert.equal(runPrplTool("prove", 'prove `triv` {\n    assert(1 + 1 == 2)\n}\n').exit_code, 0);

  const mutBad = "let x = 1\nx = 2\n";
  const fixed = runPrplTool("fix", mutBad, { fileName: "a.prpl", level: 1 });
  assert.equal(fixed.count, 1);
  assert.ok(fixed.patched.includes("let mut x = 1"));

  const fmtRes = runPrplTool("fmt", "let x=1\n");
  assert.equal(fmtRes.canonical, false);
  assert.equal(fmtRes.formatted, "let x = 1\n");

  const astRes = runPrplTool("ast", good, { fileName: "a.prpl", level: 2 });
  assert.equal(astRes.exit_code, 0);
  assert.ok(astRes.output.includes('"dbl"'));

  const fakePrefix = "AK" + "IA";
  const secRes = runPrplTool("sec", 'let k = `' + fakePrefix + 'TESTDUMMY0000001`\n', { fileName: "s.prpl" });
  assert.equal(secRes.exit_code, 1);
  assert.ok(secRes.output.includes("E035"));

  const shakeRes = runPrplTool("shake", good, { fileName: "a.prpl" });
  assert.equal(shakeRes.exit_code, 0);
  assert.ok(shakeRes.output.includes("removed main.unused"));

  const ex = PROJECTS.find((p) => p.id === "examples");
  const profRes = runPrplTool("profile", ex.files["01_adults.prpl"], {
    fileName: "01_adults.prpl",
    files: ex.files,
  });
  assert.equal(profRes.exit_code, 0);
  assert.ok(profRes.output.includes("region peak:"));
  assert.ok(profRes.output.includes("Ada"));

  const testSrc = loadPrpl("grade_test.prpl");
  const testRes = runPrplTool("test", testSrc, {
    fileName: "t.prpl",
    tier: "unit",
    coverage: true,
  });
  assert.equal(testRes.exit_code, 0);
  assert.deepEqual(testRes.executions, { vm: { tree: 1, slab: 1 } });
  const label = fs.readFileSync(path.join(HERE, "index.html"), "utf8").match(/class="sub">v([^<]+)</);
  assert.equal(testRes.compiler_version, label[1]);
  const gated = "use `std/queue`\n" + testSrc;
  assert.match(runPrplTool("test", gated, { level: 1 }).output, /E030/);
  assert.equal(runPrplTool("test", gated, { level: 2 }).exit_code, 0);
  assert.equal(runPrplTool("test", gated, { tier: "e2e" }).exit_code, 1);
  const partial = "let data = [9,10,20,30,40,50,60,70,80,5,6,7,8,9,10,11,80]";
  const result = runPrplVm("use `std/search`\n" + partial + "\nprint(search.btree(data, 5))");
  assert.equal(result.exit_code, 0, result.stderr);
  assert.equal(result.stdout, "-1\n");
  assert.ok(testRes.output.includes("PASS ok"));
  assert.ok(testRes.output.includes("coverage: 2 of 3 statements ran (66.7%)"));

  const testDefault = runPrplTool("test", testSrc);
  assert.equal(testDefault.exit_code, 0);
  assert.ok(!testDefault.output.includes("coverage:"));

  const mutRes = runPrplTool("mutate", testSrc, { fileName: "t.prpl" });
  assert.equal(mutRes.exit_code, 0);
  assert.ok(mutRes.output.includes("mutation score:"));

  const unk = runPrplTool("unknown_cmd", good);
  assert.equal(unk.exit_code, 3);
  assert.equal(unk.output, "Unknown command: unknown_cmd\n");
});

test("WasmLspClient serves live diagnostics, completions, hover, definition, symbols, actions, and formatting", () => {
  const notifications = [];
  const lsp = new WasmLspClient(DOCS.kb_json, 1, (method, params) => {
    notifications.push({ method, params });
  });
  assert.equal(lsp.nextId, 1);

  const uri = "file:///workspace/demo.prpl";
  // At initialized level 1, yield generator triggers E030 immediately
  lsp.didOpen(uri, loadPrpl("gen_yield.prpl"));
  assert.equal(lsp.versions.get(uri), 1);
  assert.ok(notifications[notifications.length - 1].params.diagnostics.some((d) => d.code === "E030"));

  // Raising level to 2 clears E030
  lsp.setLevel(2);
  assert.equal(notifications[notifications.length - 1].params.diagnostics.length, 0);

  lsp.didChange(uri, loadPrpl("lsp_add_mut_error.prpl"));
  assert.equal(lsp.versions.get(uri), 2);
  const lastDiag = notifications[notifications.length - 1];
  assert.equal(lastDiag.method, "textDocument/publishDiagnostics");
  assert.ok(lastDiag.params.diagnostics.some((d) => d.code === "E003"));

  const comps = lsp.request("textDocument/completion", {
    textDocument: { uri },
    position: { line: 0, character: 2 },
  });
  assert.equal(lsp.nextId, 2);
  assert.ok(Array.isArray(comps) && comps.length > 50);

  // Verify kb.json hover lookup works
  const hover = lsp.request("textDocument/hover", {
    textDocument: { uri },
    position: { line: 5, character: 1 },
  });
  assert.ok(hover && hover.contents);

  const syms = lsp.request("textDocument/documentSymbol", { textDocument: { uri } });
  assert.ok(Array.isArray(syms) && syms.some((s) => s.name === "add"));

  const def = lsp.request("textDocument/definition", {
    textDocument: { uri },
    position: { line: 5, character: 7 },
  });
  assert.ok(def && def.uri === uri);

  const actions = lsp.request("textDocument/codeAction", {
    textDocument: { uri },
    range: { start: { line: 4, character: 0 }, end: { line: 4, character: 5 } },
    context: { diagnostics: [] },
  });
  assert.ok(Array.isArray(actions) && actions.length >= 1);

  const edits = lsp.request("textDocument/formatting", { textDocument: { uri } });
  assert.ok(Array.isArray(edits));

  // Default constructor with no args also works cleanly
  const defaultLsp = new WasmLspClient();
  defaultLsp.didOpen("file:///workspace/ok.prpl", loadPrpl("enum_e.prpl"));
  assert.equal(defaultLsp.versions.get("file:///workspace/ok.prpl"), 1);
});

test("worker multiplexes requests, ignores stale replies and recovers after errors", async (t) => {
  const { runInWorker, stopPrplWorker } = await import("./wasm-bridge.js");
  const workers = [];
  t.mock.timers.enable({ apis: ["setTimeout"] });
  class FakeWorker {
    messages = [];
    stopped = false;
    constructor(url, options) {
      assert.equal(url.href, new URL("./prpl-worker.js", import.meta.url).href);
      assert.deepEqual(options, { type: "module" });
      workers.push(this);
    }
    postMessage(data) { this.messages.push(data); }
    terminate() { this.stopped = true; }
  }
  globalThis.Worker = FakeWorker;
  t.after(() => { stopPrplWorker(); delete globalThis.Worker; });
  const payload = { source: "print(2)" };
  const first = runInWorker("vm", payload);
  const second = runInWorker("jit", payload);
  const [worker] = workers;
  assert.equal(workers.length, 1);
  assert.deepEqual(worker.messages, [
    { id: 1, kind: "vm", payload }, { id: 2, kind: "jit", payload },
  ]);
  const reply = (data) => worker.onmessage({ data });
  reply({ id: 2, ok: true, result: 2 });
  reply({ id: 2, ok: true, result: 99 });
  reply({ id: 1, ok: false, error: "bad input" });
  assert.equal(await second, 2);
  await assert.rejects(first, /bad input/);
  const invalid = runInWorker("vm", payload);
  reply({ id: 3, ok: false });
  await assert.rejects(invalid, /Worker error/);
  const stopped = runInWorker("vm", payload);
  stopPrplWorker();
  assert.ok(worker.stopped);
  assert.deepEqual(await stopped, {
    exit_code: 124, stdout: "", stderr: "Execution stopped by user.\n",
    output: "Execution stopped by user.\n", diagnostics: [], written_files: {},
    bytes: 0, peak_bytes: 0, steps: 0, elapsedMs: 0, wasmSize: 0, compileMs: 0, wat: "",
  });
  for (const [event, message] of [[{}, "Worker crashed"], [{ message: "fatal" }, "fatal"]]) {
    const pending = runInWorker("vm", payload);
    workers.at(-1).onerror(event);
    assert.equal((await pending).stderr, message + "\n");
    assert.ok(workers.at(-1).stopped);
  }
  const deadline = runInWorker("vm", payload, 10);
  t.mock.timers.tick(10);
  const timed = await deadline;
  assert.equal(timed.output, "Execution timed out after 0s (F006).\n");
  assert.ok(workers.at(-1).stopped);
});

test("in-process fallback uses the selected engine and contains tool exceptions", async (t) => {
  const { runInWorker } = await import("./wasm-bridge.js");
  for (const kind of ["vm", "jit"]) {
    const result = await runInWorker(kind, { source: "print(42)" });
    assert.equal(result.stdout, "42\n");
    assert.match(result.engine, kind === "vm" ? /Tier-0 VM/ : /WASM-JIT/);
  }
  const bad = await runInWorker("tool", { cmd: "unknown", source: "" });
  assert.deepEqual(bad, { exit_code: 3, output: "Unknown command: unknown\n" });
  assert.equal(runPrplTool("check", "print(0)", { files: null }).exit_code, 0);
  const cyclic = {};
  cyclic.bad = cyclic;
  const trap = runPrplVm("", { files: cyclic });
  assert.match(trap.stderr, /^WASM VM trap: .*circular/i);
  assert.deepEqual({ ...trap, stderr: "", elapsedMs: 0 }, {
    exit_code: 2, stdout: "", stderr: "", diagnostics: [], written_files: {}, steps: 0,
    bytes: 0, peak_bytes: 0, elapsedMs: 0, engine: "Rust Tier-0 VM (WASM)",
  });
  const broken = { get length() { throw new Error("broken"); } };
  assert.deepEqual(runPrplTool("fmt", broken), {
    exit_code: 2, output: "WASM tool trap (fmt): broken\n",
  });
  t.mock.method(WebAssembly, "compile", async () => { throw new Error("blocked"); });
  const failed = await runPrplWasmJit("print(1)");
  assert.equal(failed.exit_code, 2);
  assert.equal(failed.stderr, "WASM-JIT error: blocked\n");
});

test("LSP protocol tracks document versions, request IDs and close events", (t) => {
  const client = new WasmLspClient();
  const uri = "file:///workspace/changes.prpl";
  const messages = [];
  t.mock.method(client.server, "handle_jsonrpc", (msg) => {
    messages.push(JSON.parse(msg));
    return "[]";
  });
  client.didOpen(uri, "print(1)");
  client.didChange(uri, "print(2)");
  client.didChange(uri, "print(3)");
  client.setLevel(3);
  client.didClose(uri);
  assert.equal(client.versions.has(uri), false);
  client.request("shutdown", {});
  assert.deepEqual(messages, [
    { jsonrpc: "2.0", method: "textDocument/didOpen", params: {
      textDocument: { uri, languageId: "prpl", version: 1, text: "print(1)" },
    } },
    ...[2, 3].map(version => ({ jsonrpc: "2.0", method: "textDocument/didChange",
      params: { textDocument: { uri, version }, contentChanges: [{ text: `print(${version})` }] },
    })),
    { jsonrpc: "2.0", method: "workspace/didChangeConfiguration", params: { settings: { level: 3 } } },
    { jsonrpc: "2.0", method: "textDocument/didClose", params: { textDocument: { uri } } },
    { jsonrpc: "2.0", id: 2, method: "shutdown", params: {} },
  ]);
});

test("JIT distinguishes fuel exhaustion at zero from other execution traps", async (t) => {
  let fuel;
  t.mock.method(WebAssembly, "instantiate", async () => ({
    exports: {
      main() { throw new Error("invalid instruction"); },
      fuel,
    },
  }));
  for (fuel of [undefined, { value: 1n }, { value: 0n }, { value: -1n }]) {
    const result = await runPrplWasmJit("print(1)");
    assert.equal(result.exit_code, 2);
    assert.equal(result.stdout, "");
    assert.equal(result.stderr, fuel && fuel.value <= 0n
      ? "F006: execution step/fuel limit exceeded (infinite loop trapped)\n"
      : "F002/Trap: invalid instruction\n");
    assert.ok(result.elapsedMs >= 0);
  }
});

test("worker fallback preserves the caller's filename and diagnostic source line", async () => {
  const { runInWorker } = await import("./wasm-bridge.js");
  for (const kind of ["vm", "jit", "tool"]) {
    const result = await runInWorker(kind, {
      cmd: "check",
      source: "let n = 1\nn = 2",
      options: { fileName: "custom.prpl", level: 1 },
    });
    assert.equal(result.exit_code, 3);
    assert.match(result.stderr || result.output, /^custom\.prpl: E003: .*\(line 2\)/);
  }
});

test("tool and VM handle exceptions without a message property", () => {
  const source = { get length() { throw "bad source"; } };
  assert.equal(runPrplTool("fmt", source).output, "WASM tool trap (fmt): bad source\n");
  const files = { toJSON() { throw "invalid files"; } };
  assert.equal(runPrplVm("", { files }).stderr, "WASM VM trap: invalid files\n");
});

function verifyProjectOutput(project, active, fileName, entry, result) {
  if (project.id === "prpl_task") {
    assert.deepEqual(result.stdout.split("\n").filter(line => line.startsWith("* ")).map(line => line.split(":")[0]),
      ["* default", "* lint", "* check"]);
  }
  if (project.id === "prpl_jq") assert.equal(result.stdout, '"checkout"\n"payments"\n"ledger"\n');
  if (project.id === "http_api_service") assert.match(result.stdout, /200 .*hello/);
  if (project.id === "prpl_grep" && fileName === entry) assert.match(result.stdout, /matched_lines=3/);
  if (project.id === "prpl_grep" && fileName !== entry) {
    assert.match(result.stdout, /DB_LOCK/);
    assert.doesNotMatch(result.stdout, /matched_lines/);
  }
  if (project.id === "vector_db" && active.startsWith("server/")) {
    assert.equal(fileName, "server/mini_qdrant_server.prpl");
    assert.equal(JSON.parse(result.stdout).result[0].id, 2);
  }
  if (project.id === "shop") {
    if (fileName === "shop_test.prpl") assert.match(result.stdout, /Grade for 50: pass/);
    else assert.match(result.stdout, /Checkout items=2 total=117\.709200/);
  }
}

test("Run resolves each bundled source file to its configured entry point and checks the result", async () => {
  for (const project of PROJECTS) {
    const {files, default_file: entry, default_engine: engine} = project;
    assert.ok(files[entry]);
    for (const active of Object.keys(files).filter(f => f.endsWith(".prpl"))) {
      const target = runTarget(project, active);
      const fileName = target?.entry ?? active;
      assert.ok(files[fileName], fileName);
      const level = project.file_levels?.[fileName] ?? project.default_level;
      const args = (target?.args ?? project.default_args)?.split(" ") ?? [];
      const run = engine === "wasm_jit" ? runPrplWasmJit : runPrplVm;
      const result = await run(files[fileName], {fileName, level, files, args});
      assert.equal(result.exit_code, 0, `${project.id}/${fileName}: ${result.stderr}`);
      verifyProjectOutput(project, active, fileName, entry, result);
    }
  }
});

test("JIT executes main once after top-level code and preserves process exit status", async () => {
  for (const source of [
    "fn main() { print(42) }\nprint(7)",
    "fn main(): int { return 7 }",
    "fn main(): int { return 2147483648 }",
    loadPrpl("jit_main_memory_fuel.prpl").trimEnd(),
  ]) {
    for (const optimize of [false, true]) {
      const vm = runPrplVm(source);
      const jit = await runPrplWasmJit(source, {optimize, treeShake: optimize});
      assert.equal(jit.stderr, "");
      assert.equal(jit.stdout, vm.stdout);
      assert.equal(jit.exit_code, vm.exit_code);
      assert.equal(jit.wat.match(/\(export "main"\)/g)?.length, 1);
    }
  }
});

test("table test bindings are checked inside the body and cannot escape", () => {
  const source = PROJECTS.find(project => project.id === "shop").files["shop_test.prpl"];
  assert.match(runPrplVm(source + "\nprint(c.score)").stderr, /E002/);
  assert.equal(runPrplVm(source).exit_code, 0);
  assert.match(runPrplTool("test", source).output, /4 passed, 0 failed/);
});

test("guaranteeBadge distinguishes every guarantee ledger category and falls back cleanly", () => {
  assert.equal(messages.guaranteeBadge("compile_time_safety"), "Compile-Time Safety");
  assert.equal(messages.guaranteeBadge("validated_input"), "Validated Input");
  assert.equal(messages.guaranteeBadge("runtime_checked"), "Runtime Checked");
  assert.equal(messages.guaranteeBadge("bounded_sampling"), "BOUNDED_PASS (Sampled)");
  assert.equal(messages.guaranteeBadge("smt_proved"), "SMT PROVED (Z3)");
  assert.equal(messages.guaranteeBadge("target_unsupported"), "Target Unsupported");
  assert.equal(messages.guaranteeBadge("custom_kind"), "custom_kind");
  assert.equal(messages.nativeRuntime, "Native prpl (Docker)");
  assert.equal(messages.nativeReady, "Native prpl Ready");
  assert.equal(messages.wasmReady, "Rust WASM Ready");
  assert.equal(messages.jitActive, "WASM-JIT Active");
  assert.equal(messages.lspReady, "LSP Ready");
  assert.equal(messages.wasmError, "WASM Error");
  assert.equal(messages.backToLesson, "← Back to lesson");
  assert.equal(messages.executionStopped, "Execution stopped by user.");
  assert.equal(messages.newFilePrompt, "New virtual file name (e.g. demo.prpl or data.csv):");
  assert.equal(messages.shareCopied(42), "Copied shareable URL (42 chars) to clipboard.");
  assert.equal(messages.shareUpdated("#x"), "Updated address bar hash: #x");
  assert.equal(messages.initFailed, "Initialization failed");
  assert.equal(messages.closeFile("a.prpl"), "Close a.prpl");
  assert.equal(messages.loadedProject("demo"), "$ loaded project: demo");
});

test("WASM browser enforces fuel limits, infinite-loop truncation, memory bounds, and wasm-lite feature rejection", async () => {
  const infSource = loadPrpl("infinite_loop_fuel.prpl");
  const jitInf = await runPrplWasmJit(infSource);
  assert.equal(jitInf.exit_code, 2);
  assert.equal(jitInf.stdout, "");
  assert.equal(jitInf.stderr, messages.fuelExhausted);

  const vmInf = runPrplVm(infSource);
  assert.equal(vmInf.exit_code, 2);
  assert.equal(vmInf.stdout, "");
  assert.match(vmInf.stderr, /F006: step limit exceeded/);

  const memResult = runPrplVm(loadPrpl("memory_bounds.prpl"), { level: 2 });
  assert.equal(memResult.exit_code, 0, memResult.stderr);
  assert.equal(memResult.stdout, "10\nfull 4016/1000\n");

  const u512Src = fs.readFileSync(
    path.join(REPO_ROOT, "assets", "prpl", "crates", "prpl-cli", "alpha88_u512_literal.prpl"),
    "utf8",
  );
  const jitU512 = await runPrplWasmJit(u512Src);
  assert.equal(jitU512.exit_code, 3);
  assert.match(jitU512.stderr, /wasm-lite: unsupported/);

  const jitGen = await runPrplWasmJit(loadPrpl("gen_yield.prpl"));
  assert.equal(jitGen.exit_code, 3);
  assert.match(jitGen.stderr, /wasm-lite:.*unsupported feature/);
});

test("browser tests report selected level and treat empty coverage/mutation populations as non-success", () => {
  const emptyMutate = runPrplTool("mutate", "test `noop` {\n    assert(true)\n}\n", { fileName: "empty.prpl" });
  assert.equal(emptyMutate.total, 0);
  assert.equal(emptyMutate.exit_code, 1);
  assert.equal(emptyMutate.empty_population, true);
  assert.ok(!emptyMutate.output.includes("100%"), `Empty mutation must never report 100%: ${emptyMutate.output}`);

  const emptyCov = runPrplTool("test", "test `empty` {\n    assert(true)\n}\n", {
    fileName: "cov.prpl",
    level: 2,
    coverage: true,
  });
  assert.equal(emptyCov.level, 2);
  if (/coverage:\s*0\s+of\s+0\s+statements ran/.test(emptyCov.output)) {
    assert.equal(emptyCov.exit_code, 1);
    assert.equal(emptyCov.empty_population, true);
  }
  assert.ok(!emptyCov.output.includes("0 of 0 statements ran (100"), emptyCov.output);

  const levelTest = runPrplTool("test", "use `std/queue`\ntest `q` {\n    assert(true)\n}\n", {
    fileName: "lvl_test.prpl",
    level: 1,
  });
  assert.equal(levelTest.level, 1);
  assert.equal(levelTest.exit_code, 3);
  assert.match(levelTest.output, /E030/);
});

test("worker cancelKey cancels obsolete in-flight requests and drops late replies", async (t) => {
  const { runInWorker, stopPrplWorker } = await import("./wasm-bridge.js");
  const workers = [];
  class FakeWorker {
    messages = [];
    stopped = false;
    constructor() { workers.push(this); }
    postMessage(data) { this.messages.push(data); }
    terminate() { this.stopped = true; }
  }
  globalThis.Worker = FakeWorker;
  t.after(() => { stopPrplWorker(); delete globalThis.Worker; });
  const first = runInWorker("tool", { cmd: "ast", source: "let a = 1\n" }, 15000, "ast");
  const second = runInWorker("tool", { cmd: "ast", source: "let a = 2\n" }, 15000, "ast");
  const firstResult = await first;
  assert.equal(firstResult.cancelled, true);
  assert.equal(firstResult.exit_code, 124);
  const [worker] = workers;
  const firstId = worker.messages[0].id;
  const secondId = worker.messages[1].id;
  // Late reply for cancelled first request is silently dropped; second resolves normally
  worker.onmessage({ data: { id: firstId, ok: true, result: { output: "stale" } } });
  worker.onmessage({ data: { id: secondId, ok: true, result: { output: "fresh" } } });
  assert.deepEqual(await second, { output: "fresh" });
  assert.equal(cancelWorkerRequests("nonexistent"), 0);
});

test("Share snippet and multi-file project round-trip executes identically", () => {
  const snippet = "let msg = `Καλημέρα 🌍`\nprint(msg)\n";
  const snippetHash = encodeShareSnippet(snippet, 3);
  const decodedSnippet = decodeShareHash(snippetHash);
  assert.deepEqual(decodedSnippet, { kind: "snippet", code: snippet, level: 3 });
  assert.equal(runPrplVm(decodedSnippet.code, { level: decodedSnippet.level }).stdout, "Καλημέρα 🌍\n");

  const projectFiles = {
    "pkg.toml": '[package]\nname = "shared_demo"\n',
    "helper.prpl": "fn double_val(n: int): int {\n    return n * 2\n}\n",
    "main.prpl": "print(double_val(21))\n",
  };
  const projHash = encodeShareProject(projectFiles, "main.prpl", 2);
  const decodedProj = decodeShareHash(projHash);
  assert.deepEqual(decodedProj, {
    kind: "project",
    files: projectFiles,
    activeFile: "main.prpl",
    level: 2,
  });
  const res = runPrplVm(decodedProj.files[decodedProj.activeFile], {
    fileName: decodedProj.activeFile,
    files: decodedProj.files,
    level: decodedProj.level,
  });
  assert.equal(res.exit_code, 0, res.stderr);
  assert.equal(res.stdout, "42\n");
  assert.equal(decodeShareHash("#files=!!!not-valid!!!"), null);
  assert.equal(decodeShareHash(""), null);
});

test("web/pkg WASM artifact metadata and exports match the candidate build contract", () => {
  assert.deepEqual(Array.from(WASM_BYTES.subarray(0, 8)), [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  assert.ok(WASM_BYTES.length > 100_000, `Unexpectedly small WASM artifact: ${WASM_BYTES.length}`);
  const sha256 = crypto.createHash("sha256").update(WASM_BYTES).digest("hex");
  assert.match(sha256, /^[0-9a-f]{64}$/);

  const jsGlue = fs.readFileSync(path.join(HERE, "pkg", "prpl_wasm_web.js"), "utf8");
  for (const sym of [
    "PrplWasmLsp",
    "prpl_run_vm_with_flags",
    "prpl_compile_wasm_lite",
    "prpl_check",
    "prpl_fix",
    "prpl_fmt",
    "prpl_project_ast",
    "prpl_sec",
    "prpl_project_shake",
    "prpl_profile",
    "prpl_test_vm",
    "prpl_mutate",
    "prpl_prove",
  ]) {
    assert.ok(jsGlue.includes(sym), `Missing required WASM export in web/pkg/prpl_wasm_web.js: ${sym}`);
  }

  const rootVersion = fs.readFileSync(path.join(REPO_ROOT, "VERSION"), "utf8").trim();
  const probe = runPrplTool("test", "test `v` {\n    assert(1 == 1)\n}\n", { fileName: "v.prpl" });
  assert.equal(probe.compiler_version, rootVersion);
});

test("WASM test runner executes 12-http-services with self-signed TLS cert without trapping", () => {
  const md = fs.readFileSync(path.join(REPO_ROOT, "docs/language/12-http-services.md"), "utf8");
  const blocks = [...md.matchAll(/```prpl\n([\s\S]*?)```/g)].map((m) => m[1]);
  assert.ok(blocks.length > 0, "12-http-services.md must contain a PRPL lesson block");
  const res = runPrplTool("test", blocks[blocks.length - 1], { fileName: "scratch.prpl", level: 2 });
  assert.equal(res.exit_code, 0, res.output);
  assert.equal(res.passed, 1, res.output);
  assert.equal(res.failed, 0, res.output);
  assert.match(res.output, /PASS HTTP Route Decorators, JWT Auth, Validation, OpenAPI, and TLS/);
  assert.match(res.output, /http app ok: 200 401 400 201 200 text\/event-stream/);
});

test("messages catalog exposes exact UI strings and formatters", () => {
  assert.equal(messages.fuelExhausted, "F006: execution step/fuel limit exceeded (infinite loop trapped)\n");
  assert.equal(messages.jitTrap(new Error("boom")), "F002/Trap: boom\n");
  assert.equal(messages.jitError("bad"), "WASM-JIT error: bad\n");
  assert.equal(messages.vmTrap("halt"), "WASM VM trap: halt\n");
  assert.equal(messages.toolTrap("fmt", "oops"), "WASM tool trap (fmt): oops\n");
  assert.equal(messages.unknownCommand("nope"), "Unknown command: nope\n");
  assert.equal(messages.commandFailure("net"), "Command failed. Retry after checking the connection. net");
  assert.equal(messages.projectOpened("a.prpl"), "Opened a.prpl. Press Run (Ctrl+Enter). JIT supports a subset of PRPL.");
  assert.equal(messages.runEntry("a.prpl"), "Run a.prpl with the current project files and arguments (Ctrl+Enter)");
  assert.equal(messages.formatStatus(true), "Already canonical.");
  assert.equal(messages.formatStatus(false), "Formatted to canonical PRPL.");
  assert.equal(messages.commandHeader("run", "a.prpl", "vm"), "$ prpl run a.prpl  [vm]");
  assert.equal(messages.nativeExit(0), "native Docker | exit 0");
  assert.equal(messages.vmStats({ steps: 3, peak_bytes: 64, elapsedMs: 2, exit_code: 0 }), "3 steps | 64 B peak | 2 ms | exit 0");
  assert.equal(messages.jitStats({ wasmSize: 120, compileMs: 1, elapsedMs: 2, exit_code: 0 }), "120 bytes .wasm | compile 1 ms | exec 2 ms | exit 0");
  assert.equal(messages.nativeRunStats(5, 0), "native Docker | 5 ms | exit 0");
  assert.equal(messages.nativeRequestFailed("/run", 500), "Native API /run failed with HTTP 500");
  assert.equal(messages.unknownWorkerRequest("x"), "Unknown worker request kind: x");
  assert.equal(messages.statusLevel(2), "Level 2");
  assert.equal(messages.shareCopied(42), "Copied shareable URL (42 chars) to clipboard.");
  assert.equal(messages.shareUpdated("#abc"), "Updated address bar hash: #abc");
  assert.equal(messages.closeFile("a.prpl"), "Close a.prpl");
  assert.equal(messages.loadedProject("demo"), "$ loaded project: demo");
  assert.equal(messages.unsavedEditsConfirm("demo"), "Discard unsaved edits in demo and switch projects?");
  for (const [key, expected] of [
    ["noOutput", "(no output)"],
    ["lessonFilesUnavailable", "Could not load the lesson files."],
    ["jitUnsupported", "This program uses features outside the WASM-JIT subset. Select Tier-0 VM and press Run."],
    ["run", "Run"],
    ["runVm", "Run with Tier-0 VM"],
    ["runProject", "Run project"],
    ["runFile", "Run (Ctrl+Enter)"],
    ["running", "Running…"],
    ["noFixes", "(no fixes needed)"],
    ["noWat", "No WAT generated (check compilation error in Output)."],
    ["noSpans", "No OpenTelemetry spans captured for this run."],
    ["noProblems", "No problems in this file."],
    ["tryInEditor", "Try in Editor"],
    ["scrollTable", "Scrollable table"],
    ["nativeRuntime", "Native prpl (Docker)"],
    ["nativeReady", "Native prpl Ready"],
    ["wasmReady", "Rust WASM Ready"],
    ["jitActive", "WASM-JIT Active"],
    ["lspReady", "LSP Ready"],
    ["wasmError", "WASM Error"],
    ["statusEngineVm", "Engine: Tier-0 WASM VM"],
    ["statusEngineJit", "Engine: wasm-lite JIT"],
    ["statusEngineNative", "Engine: Native prpl (Docker)"],
    ["backToLesson", "← Back to lesson"],
    ["executionStopped", "Execution stopped by user."],
    ["newFilePrompt", "New virtual file name (e.g. demo.prpl or data.csv):"],
    ["initFailed", "Initialization failed"],
    ["unsavedEditsWarning", "You have unsaved PRPL edits in this session."],
    ["emptyMutationPopulation", "No mutants generated (empty mutation population is not a passing score).\n"],
  ]) {
    assert.equal(messages[key], expected, `messages.${key}`);
  }
});
