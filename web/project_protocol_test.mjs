import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { nativeMessages } from "./native_lsp_test_client.mjs";
import { PrplWasmLsp } from "./pkg/prpl_wasm_web.js";
import { runPrplTool } from "./wasm-bridge.js";

const types = 'type Person = { name: text }\ntype Team = { lead: Person }\n';
const binding = 'let team: Team = { lead: { name: "Ada" } }\n';
const manifest = readFileSync(new URL("../examples/account_types/pkg.toml", import.meta.url), "utf8");
const library = types + 'fn used(): int { return 7 }\nfn unused(): int { return 2 }\n';
const entry = 'let { name } = { name: "Ada" }\nprint(used(), name)\n';

function editing(root, virtual) {
  const uri = name => pathToFileURL(join(root, name)).href;
  const messages = [];
  function send(method, params, id) {
    messages.push({ jsonrpc: "2.0", method, params, id });
  }
  function open(name, text) {
    send("textDocument/didOpen", { textDocument: { uri: uri(name), text } });
  }
  function change(name, text) {
    send("textDocument/didChange", { textDocument: { uri: uri(name) }, contentChanges: [{ text }] });
  }
  function query(id, text, method = "completion") {
    change("main.prpl", text);
    const lines = text.split("\n");
    const position = { line: lines.length - 1, character: lines.at(-1).length };
    send("textDocument/" + method, { textDocument: { uri: uri("main.prpl") }, position }, id);
  }
  const projectFiles = { [uri("pkg.toml")]: manifest, [uri("people.prpl")]: library };
  send("initialize", virtual ? { initializationOptions: { projectFiles } } : {}, 0);
  open("main.prpl", "");
  open("other/people.prpl", "type Foreign = { wrong: int }");
  open("ignore_test.prpl", "type TestOnly = { wrong: int }");
  query(7, "let owner: Pe");
  query(8, "let owner: Person", "definition");
  query(9, 'fn helper(secret: int): int { return secret }\nlet { name: alias } = { name: "Ada" }\nal');
  query(10, "Foreign", "hover");
  query(1, types + binding + "fn show(): text { return team.lead.");
  query(2, types + binding + "fn show(team: Person): text { return team.na");
  open("people.prpl", types);
  query(11, "let owner: Pe");
  query(3, binding + "team.lead.");
  query(4, binding + "team.lead.name", "hover");
  change("people.prpl", types.replace("name:", "city:"));
  query(5, binding + "team.lead.c");
  change("people.prpl", types);
  query(6, binding + "team.lead.");
  change("main.prpl", 'print("🌍 Person", Person) // Person');
  change("other/people.prpl", types);
  send("textDocument/rename", {
    textDocument: { uri: uri("main.prpl") }, position: { line: 0, character: 20 }, newName: "Resident",
  }, 12);
  change("main.prpl", "print(1)\nlet later = 7");
  send("textDocument/completion", { textDocument: { uri: uri("main.prpl") }, position: { line: 0, character: 0 } }, 13);
  change("main.prpl", 'export fn demo(): int { return 1 }\ntest "🌍 demo" { assert(true) }\nprove "limit" { assert(true) }');
  send("textDocument/documentSymbol", { textDocument: { uri: uri("main.prpl") } }, 14);
  return messages;
}

function checkReplies(replies) {
  const result = id => replies.find(reply => reply.id === id)?.result;
  for (const id of [1, 2, 3, 5, 6]) {
    const labels = result(id).map(item => item.label);
    assert.ok(labels.includes(id === 5 ? "city" : "name"), JSON.stringify({ id, labels }));
    assert.ok(!labels.includes(id === 5 ? "name" : "city"));
    assert.ok(!labels.includes("wrong"));
  }
  assert.match(result(4).contents.value, /name: text/);
  const labels = id => result(id).map(item => item.label);
  assert.ok(labels(7).includes("used"), "Missing unopened function");
  assert.ok(!labels(11).includes("used"), "Ignored unsaved replacement");
  for (const id of [7, 11]) {
    assert.equal(labels(id).filter(name => name === "Person").length, 1);
    assert.ok(!labels(id).includes("Foreign") && !labels(id).includes("TestOnly"));
  }
  assert.match(result(8).uri, /\/people\.prpl$/);
  assert.deepEqual(result(8).range, { start: { line: 0, character: 5 }, end: { line: 0, character: 11 } });
  assert.ok(labels(9).includes("alias") && !labels(9).includes("secret"));
  assert.equal(result(10), null);
  const changes = Object.entries(result(12).changes);
  assert.equal(changes.length, 2);
  assert.ok(changes.every(([uri]) => !uri.includes("/other/")));
  const edits = changes.find(([uri]) => uri.endsWith("/main.prpl"))[1];
  assert.equal(edits.length, 1);
  assert.equal(edits[0].range.start.character, 'print("🌍 Person", '.length);
  assert.ok(!labels(13).includes("later"));
  const outline = result(14).map(({ name, selectionRange: { start, end } }) =>
    [name, start.line, start.character, end.character]);
  assert.deepEqual(outline, [["demo", 0, 10, 14], ["🌍 demo", 1, 6, 13], ["limit", 2, 7, 12]]);
}

export function checkProject(cli) {
  const root = mkdtempSync(join(tmpdir(), "prpl-project-"));
  try {
    const files = { "pkg.toml": manifest, "people.prpl": library, "main.prpl": entry, "ignore_test.prpl": "invalid !" };
    for (const [name, text] of Object.entries(files)) writeFileSync(join(root, name), text);
    checkReplies(nativeMessages(cli, editing(root, false)));
    const messages = editing(root, true);
    const server = new PrplWasmLsp("");
    checkReplies(messages.flatMap(message => JSON.parse(server.handle_jsonrpc(JSON.stringify(message)))));
    server.free();
    for (const cmd of ["ast", "shake"]) {
      const args = cmd === "ast" ? [cmd, "--json"] : [cmd];
      const native = spawnSync(cli, [...args, join(root, "main.prpl")], { encoding: "utf8" });
      assert.equal(native.status, 0, native.stderr);
      const wasm = runPrplTool(cmd, entry, { files });
      assert.equal(wasm.exit_code, 0, wasm.output);
      if (cmd === "ast") {
        assert.deepEqual(wasm.meta.types, ["Person", "Team"]);
        assert.deepEqual(wasm.meta.bindings, [{ name: "name", span: { start: 6, end: 10 } }]);
        assert.deepEqual(JSON.parse(native.stdout), { ...wasm.meta, file: join(root, "main.prpl") });
      } else {
        assert.match(wasm.output, /removed main\.unused /);
        assert.doesNotMatch(wasm.output, /removed main\.used /);
        assert.equal(native.stdout.trim(), wasm.output.trim());
      }
    }
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}
