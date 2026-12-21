import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { nativeMessages } from "./native_lsp_test_client.mjs";
import { PrplWasmLsp } from "./pkg/prpl_wasm_web.js";
import { runPrplTool, runPrplVm } from "./wasm-bridge.js";

const projects = JSON.parse(readFileSync(new URL("./projects.json", import.meta.url)));
const { files, default_file: fileName } = projects.find(p => p.id === "payments_workspace");
const entry = new URL("../examples/21_payments_workspace/" + fileName, import.meta.url);
const source = files[fileName];

function checkPayments(cli) {
  const run = (...args) => execFileSync(cli, [...args, fileURLToPath(entry)], { encoding: "utf8" });
  const expected = run("run", "--vm");
  assert.match(expected, /gross=125050 score=65 approved=true net=124737/);
  for (const treeShake of [false, true]) {
    const result = runPrplVm(source, { fileName, files, treeShake });
    assert.equal(result.exit_code, 0, result.stderr);
    assert.equal(result.stdout, expected);
  }
  const ast = runPrplTool("ast", source, { fileName, files });
  assert.equal(ast.exit_code, 0, ast.output);
  assert.deepEqual(ast.meta.functions, JSON.parse(run("ast", "--json")).functions);
  assert.equal(ast.meta.functions.length, 6);
  const shake = runPrplTool("shake", source, { fileName, files });
  assert.equal(shake.output.trim(), run("shake").trim());
  assert.match(shake.output, /kept 6 declarations, removed 0/);
  const denied = { ...files, "money/lib.prpl": files["money/lib.prpl"].replace("export fn to_minor_units", "fn to_minor_units") };
  assert.match(runPrplVm(source, { fileName, files: denied }).stderr, /E002/);
  const missing = { ...files };
  delete missing["money/pkg.toml"];
  assert.notEqual(runPrplVm(source, { fileName, files: missing }).exit_code, 0);
  assert.equal(runPrplVm(source, { fileName, files }).stdout, expected);
}

function queries() {
  const uri = name => "file:///workspace/" + name;
  const projectFiles = Object.fromEntries(Object.entries(files).map(([name, text]) => [uri(name), text]));
  const messages = [];
  function send(method, params, id) {
    messages.push({ jsonrpc: "2.0", method, params, id });
  }
  send("initialize", { initializationOptions: { projectFiles } }, 0);
  const textDocument = { uri: uri(fileName) };
  const schema = 'export type Price = { amount: int }\nexport fn quote(): Price { return { amount: 10 } }\nfn hidden(): int { return 1 }';
  const library = { uri: uri("money/lib.prpl") };
  send("textDocument/didOpen", { textDocument: { ...library, text: schema } });
  send("textDocument/didOpen", { textDocument: { ...textDocument, text: "" } });
  function complete(id, last) {
    const text = 'use `money`\n' + last;
    send("textDocument/didChange", { textDocument, contentChanges: [{ text }] });
    send("textDocument/completion", { textDocument, position: { line: 1, character: last.length } }, id);
  }
  complete(1, "money.");
  complete(2, "money.quote().");
  send("textDocument/didChange", { textDocument: library, contentChanges: [{ text: schema.replaceAll("amount", "cents") }] });
  complete(3, "money.quote().c");
  return messages;
}

function checkQueries(replies) {
  const labels = id => replies.find(reply => reply.id === id).result.map(item => item.label);
  assert.deepEqual(labels(1).sort(), ["Price", "quote"]);
  assert.ok(labels(2).includes("amount"), JSON.stringify(labels(2)));
  assert.ok(labels(3).includes("cents"));
  assert.ok(!labels(3).includes("amount"));
}

export function checkWorkspace(cli) {
  checkPayments(cli);
  const messages = queries();
  checkQueries(nativeMessages(cli, messages));
  const server = new PrplWasmLsp("");
  checkQueries(messages.flatMap(message => JSON.parse(server.handle_jsonrpc(JSON.stringify(message)))));
  server.free();
}
