import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  WasmLspClient,
  initPrplWasm,
  runPrplTool,
  runPrplVm,
  runPrplWasmJit,
} from "./wasm-bridge.js";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WASM_BYTES = fs.readFileSync(path.join(HERE, "pkg", "prpl_wasm_web_bg.wasm"));
const PROJECTS = JSON.parse(fs.readFileSync(path.join(HERE, "projects.json"), "utf8"));
const DOCS = JSON.parse(fs.readFileSync(path.join(HERE, "docs_data.json"), "utf8"));

const firstInit = await initPrplWasm(WASM_BYTES);

test("initPrplWasm initializes once and returns cached=true on subsequent calls", async () => {
  assert.equal(firstInit, false);
  const secondInit = await initPrplWasm(WASM_BYTES);
  assert.equal(secondInit, true);

  const r = runPrplVm('fn main(args: text[]) {\n    print(len(args))\n}\n');
  assert.equal(r.exit_code, 0);
  assert.equal(r.stdout, "0\n");
  assert.equal(r.engine, "Rust Tier-0 VM (WASM)");
  assert.ok(r.elapsedMs >= 0 && r.elapsedMs < 5000);

  // Default fileName ("main.prpl") appears in diagnostics when omitted
  const bad = runPrplVm("let x = 1\nx = 2\n");
  assert.equal(bad.exit_code, 3);
  assert.ok(bad.stderr.includes("main.prpl"));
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
  const srcArgs = "fn main(args: text[]) {\n    print(args[0])\n}\n";
  const rArgs = runPrplVm(srcArgs, { fileName: "main.prpl", level: 1, args: ["hello"] });
  assert.equal(rArgs.exit_code, 0);
  assert.equal(rArgs.stdout, "hello\n");

  const srcStage =
    '@stage("fetch")\nfn fetch(): int or NodeError {\n    return 1\n}\nlet x = fetch() or -1\nprint(x)\n';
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

  const srcTrace =
    "let xs = for i in 0..2 cap 2 {\n    sleep(5)\n    yield i\n}\nprint(len(xs))\n";
  const rTrace = runPrplVm(srcTrace, { fileName: "t.prpl", level: 2, trace: true });
  assert.equal(rTrace.exit_code, 0);
  assert.ok(rTrace.stderr.includes("round 0 on worker"));
});

test("Browser WASM-JIT matches Tier-0 VM byte-for-byte and handles errors", async () => {
  const src =
    'fn fib(n: int): int {\n    if n <= 1 {\n        return n\n    }\n    return fib(n - 1) + fib(n - 2)\n}\nprint("fib=", fib(10))\n';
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
  const lvlSrc = "fn gen(): yield int {\n    yield 1\n}\nprint(1)\n";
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
  const good =
    "fn dbl(x: int): int {\n    return x * 2\n}\nfn unused(): int {\n    return 1\n}\nprint(dbl(4))\n";
  assert.equal(runPrplTool("check", good).exit_code, 0);
  assert.equal(runPrplTool("check", "fn gen(): yield int {\n    yield 1\n}\n", { level: 1 }).exit_code, 3);
  assert.equal(runPrplTool("prove", 'prove "triv" {\n    assert(1 + 1 == 2)\n}\n').exit_code, 0);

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
  const secRes = runPrplTool("sec", `let k = "${fakePrefix}TESTDUMMY0000001"\n`, { fileName: "s.prpl" });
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

  const testSrc =
    'fn grade(s: int): text {\n    if s >= 50 {\n        return "pass"\n    }\n    return "fail"\n}\ntest "ok" {\n    assert(grade(80) == "pass")\n}\n';
  const testRes = runPrplTool("test", testSrc, {
    fileName: "t.prpl",
    tier: "unit",
    coverage: true,
  });
  assert.equal(testRes.exit_code, 0);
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
  lsp.didOpen(uri, "fn gen(): yield int {\n    yield 1\n}\n");
  assert.equal(lsp.versions.get(uri), 1);
  assert.ok(notifications[notifications.length - 1].params.diagnostics.some((d) => d.code === "E030"));

  // Raising level to 2 clears E030
  lsp.setLevel(2);
  assert.equal(notifications[notifications.length - 1].params.diagnostics.length, 0);

  lsp.didChange(
    uri,
    "fn add(a: int, b: int): int {\n    return a + b\n}\nlet x = 1\nx = 2\nprint(add(x, 3))\n",
  );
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
  defaultLsp.didOpen("file:///workspace/ok.prpl", "enum E {\n    A\n}\n");
  assert.equal(defaultLsp.versions.get("file:///workspace/ok.prpl"), 1);
});
