import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { nativeMessages } from "./native_lsp_test_client.mjs";
import { initSync, PrplWasmLsp } from "./pkg/prpl_wasm_web.js";

import { source as fixture, corrected, repaired, fields as properties, prefix } from "./csv_edit_cases.mjs";
import { checkEdits } from "./csv_ast_test.mjs";
import { checkProject } from "./project_protocol_test.mjs";
import { checkWorkspace } from "./workspace_protocol_test.mjs";
const source = fixture + "\ntype Unrelated = { unrelated: text }\n";
const uri = "file:///csv_rows/main.prpl";
const messages = [];
const textDocument = { uri };
function notify(method, params) {
  messages.push({ jsonrpc: "2.0", method, params });
}
function request(method, params) {
  const id = messages.length + 1;
  messages.push({ jsonrpc: "2.0", id, method, params });
  return id;
}
let version = 1;
function change(text) {
  notify("textDocument/didChange", { textDocument: { uri, version: ++version }, contentChanges: [{ text }] });
}
function at(text, cursor) {
  const lines = text.slice(0, cursor).split("\n");
  return { line: lines.length - 1, character: lines.at(-1).length };
}
function complete(text, receiver, fragment = "") {
  const probe = text + "\nprint(" + receiver + "." + fragment + ")\n";
  change(probe);
  return request("textDocument/completion", { textDocument, position: at(probe, probe.lastIndexOf(")")) });
}
request("initialize", {});
notify("initialized", {});
notify("textDocument/didOpen", { textDocument: { uri, languageId: "prpl", version, text: source } });
const edits = [[repaired, "city"], [corrected, "label"], [fixture, "station"]].map(([text, local]) => {
  const completion = complete(text, local, prefix);
  change(text);
  const hover = properties.map(([field, type]) => {
    const name = field === "station" ? local : field;
    const index = text.indexOf("= " + name + "\n");
    assert.ok(index >= 0);
    const start = at(text, index + 2);
    const end = at(text, index + 2 + name.length);
    const id = request("textDocument/hover", { textDocument, position: start });
    return { name, type, id, start, end };
  });
  return { completion, hover };
});
const fields = complete(source, "row");
const methods = Object.fromEntries(["station", "count", "online"].map(name => [name, complete(source, name)]));
change(source);
const hovers = ["station", "count", "online"].map(name => {
  const start = source.indexOf("= " + name + "\n") + 2;
  const position = at(source, start);
  const id = request("textDocument/hover", { textDocument, position });
  return { id, name, range: { start: position, end: at(source, start + name.length) } };
});
const stale = source.replace("station: text", "city: text") + "\nprint(row.station)\n";
const renamed = complete(stale, "row");
const namedRow = 'type Reading = { station: text }\nlet row: Reading = { station: `north` }\n';
change(namedRow + "print(row.keys, row.values, row.len)");
const missingSource = namedRow + 'print(`😀`, row.missing, row.absent)';
change(missingSource);
change(stale);
change(stale.replaceAll("station", "city"));
notify("textDocument/didClose", { textDocument });
request("shutdown", null);
notify("exit", null);

function check(engine, replies) {
  function response(id) {
    const reply = replies.find(message => message.id === id);
    assert.ok(reply, engine + " missing response " + id);
    return reply.result;
  }
  const fieldNames = id => response(id).filter(item => item.kind === 5).map(item => item.label).sort();
  for (const edit of edits) {
    assert.ok(response(edit.completion).some(item => item.label === "upper"), engine);
    for (const { name, type, id, start, end } of edit.hover) {
      assert.ok(response(id)?.contents.value.includes(name + ": " + type), engine + " " + name);
      assert.deepEqual(response(id).range, { start, end });
    }
  }
  const actual = {
    fields: fieldNames(fields),
    renamed: fieldNames(renamed),
    upper: Object.fromEntries(Object.entries(methods).map(([name, id]) => [name, response(id).some(it => it.label === "upper")])),
    hovers: hovers.map(({id}) => response(id)),
  };

  assert.deepEqual(actual.fields, ["count", "keys", "len", "online", "station", "values"]);
  assert.deepEqual(actual.renamed, ["city", "count", "keys", "len", "online", "values"]);
  assert.deepEqual(actual.upper, {station: true, count: false, online: false});
  for (const [i, type] of ["text", "int", "bool"].entries()) {
    assert.ok(actual.hovers[i]?.contents.value.includes(hovers[i].name + ": " + type), hovers[i].name);
    assert.deepEqual(actual.hovers[i].range, hovers[i].range);
  }
  const diagnostics = replies.filter(msg => msg.method === "textDocument/publishDiagnostics");
  const errors = msg => msg.params.diagnostics.filter(d => d.severity === 1);
  assert.deepEqual(errors(diagnostics[0]), []);
  assert.deepEqual(errors(diagnostics.at(-5)), [], engine + " record properties");
  const missing = errors(diagnostics.at(-4));
  assert.deepEqual(missing.map(d => d.code), ["E005", "E005"]);
  for (const field of ["missing", "absent"]) {
    const diagnostics = missing.filter(d => d.message.includes("no field " + field));
    assert.equal(diagnostics.length, 1);
    const start = missingSource.lastIndexOf("." + field) + 1;
    assert.deepEqual(diagnostics[0].range, {start: at(missingSource, start), end: at(missingSource, start + field.length)});
  }
  assert.equal(errors(diagnostics.at(-3)).filter(d => d.message.includes("no field station")).length, 1);
  assert.deepEqual(errors(diagnostics.at(-2)), []);
}

initSync({ module: readFileSync(new URL("./pkg/prpl_wasm_web_bg.wasm", import.meta.url)) });
const wasm = new PrplWasmLsp(readFileSync(new URL("../docs/kb.json", import.meta.url), "utf8"));
const wasmReplies = messages.flatMap(message => JSON.parse(wasm.handle_jsonrpc(JSON.stringify(message))));
wasm.free();
const cli = process.argv[2];
assert.ok(cli, "Pass the candidate CLI path");
checkEdits(cli);
checkProject(cli);
checkWorkspace(cli);
const results = [["native", nativeMessages(cli, messages)], ["WASM", wasmReplies]];
const failures = [];
for (const [engine, replies] of results) {
  try { check(engine, replies); } catch (error) { failures.push(error); }
}
if (failures.length) throw new AggregateError(failures, "Typed CSV protocol checks failed");
console.log("Native and WASM language servers passed the typed CSV protocol checks.");
