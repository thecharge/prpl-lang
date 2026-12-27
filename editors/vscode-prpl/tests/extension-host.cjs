"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const vscode = require("vscode");

async function until(description, predicate) {
  const end = Date.now() + 10000;
  while (Date.now() < end) {
    if (await predicate()) return;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  assert.fail(description);
}

async function replace(editor, source) {
  const doc = editor.document;
  const last = doc.positionAt(doc.getText().length);
  assert.ok(await editor.edit(edit => edit.replace(new vscode.Range(0, 0, last.line, last.character), source)));
}

async function fields(editor, source, present, absent) {
  const text = source + "\nprint(row.)";
  await replace(editor, text);
  const doc = editor.document;
  const list = await vscode.commands.executeCommand("vscode.executeCompletionItemProvider", doc.uri, doc.positionAt(text.length - 1), ".");
  for (const name of present) assert.equal(list.items.filter(item => item.label === name).length, 1, name);
  assert.ok(!list.items.some(item => item.label === absent), absent);
}

async function types(editor, source) {
  await replace(editor, source);
  for (const [field, type] of [["station", "text"], ["count", "int"], ["online", "bool"]]) {
    const doc = editor.document;
    const pos = doc.positionAt(source.indexOf("= " + field + "\n") + 2);
    const hovers = await vscode.commands.executeCommand("vscode.executeHoverProvider", doc.uri, pos);
    const hover = hovers.find(h => h.contents.some(content => content.value.includes(field + ": " + type)));
    assert.ok(hover, field);
    assert.equal(doc.getText(hover.range), field);
  }
}

async function spelling(editor) {
  const doc = editor.document;
  await replace(editor, "// 🌍 performace\n");
  const warnings = () => vscode.languages.getDiagnostics(doc.uri).filter(d => d.code === "W010");
  await until("Expected a W010 spelling diagnostic", () => warnings().length === 1);
  const range = warnings()[0].range;
  assert.equal(doc.getText(range), "performace");
  const actions = await vscode.commands.executeCommand("vscode.executeCodeActionProvider", doc.uri, range);
  const fix = actions.find(action => action.title.includes("performance"));
  assert.ok(fix?.edit && await vscode.workspace.applyEdit(fix.edit));
  assert.equal(doc.getText(), "// 🌍 performance\n");
  await until("The spelling warning persisted after correction", () => warnings().length === 0);
}

async function immutableBinding(editor) {
  const doc = editor.document;
  await replace(editor, "let count = 0\ncount += 1\n");
  const error = () => vscode.languages.getDiagnostics(doc.uri).find(d => d.code === "E003");
  await until("Expected E003", error);
  const actions = await vscode.commands.executeCommand("vscode.executeCodeActionProvider", doc.uri, error().range);
  const fix = actions.find(action => action.title.includes("E003"));
  assert.ok(fix?.edit && await vscode.workspace.applyEdit(fix.edit));
  assert.equal(doc.getText(), "let mut count = 0\ncount += 1\n");
  await until("Expected E003 to clear", () => !error());
}

async function starter(folder) {
  const file = name => vscode.Uri.joinPath(folder, "starter", name);
  const doc = await vscode.workspace.openTextDocument(file("main.prpl"));
  const editor = await vscode.window.showTextDocument(doc);
  const position = doc.positionAt(doc.getText().indexOf("greet(") + 3);
  const suggestions = await vscode.commands.executeCommand("vscode.executeCompletionItemProvider", doc.uri, position);
  assert.ok(suggestions.items.some(item => item.label === "greet" && item.kind === vscode.CompletionItemKind.Function));
  const targets = await vscode.commands.executeCommand("vscode.executeDefinitionProvider", doc.uri, position);
  assert.equal(targets.length, 1);
  assert.equal(targets[0].uri.toString(), file("greeting.prpl").toString());
  const library = await vscode.workspace.openTextDocument(targets[0].uri);
  assert.equal(library.getText(targets[0].range), "greet");
  const sibling = await vscode.window.showTextDocument(library, vscode.ViewColumn.Beside);
  const person = "type Person = { name: text }";
  await replace(sibling, person);
  const source = "let row: Person = { name: `Ada` }";
  assert.ok(await library.save());
  await replace(editor, source + "\nprint(row.name)\n");
  const missing = () => vscode.languages.getDiagnostics(doc.uri).some(d => /no field '?name/.test(d.message));
  await replace(sibling, person.replace("name:", "city:"));
  assert.ok(await library.save());
  await until("Expected the sibling save to invalidate row.name", missing);
  await replace(sibling, person);
  assert.ok(await library.save());
  await until("Expected row.name to recover after saving", () => !missing());
  await fields(editor, source, ["name"], "city");
  await replace(sibling, person.replace("name:", "city:"));
  await fields(editor, source.replace("name:", "city:"), ["city"], "name");
}

async function debuggerSelection(folder) {
  const file = vscode.Uri.joinPath(folder.uri, "debug.prpl");
  await vscode.workspace.fs.writeFile(file, Buffer.from("print(7)\n"));
  let initialized = false;
  const tracker = vscode.debug.registerDebugAdapterTrackerFactory("prpl", {
    createDebugAdapterTracker() {
      return {
        onDidSendMessage(message) {
          if (message.command === "initialize" && message.success === true) initialized = true;
        },
      };
    },
  });
  try {
    assert.ok(await vscode.debug.startDebugging(folder, {
      type: "prpl", request: "launch", name: "Compiler selection", program: file.fsPath,
    }));
    await until("Expected the selected debug adapter to initialize", () => initialized);
  } finally {
    tracker.dispose();
    await vscode.debug.stopDebugging();
  }
}

exports.run = async function run() {
  const folder = vscode.workspace.workspaceFolders[0].uri;
  const doc = await vscode.workspace.openTextDocument(vscode.Uri.joinPath(folder, "main.prpl"));
  const editor = await vscode.window.showTextDocument(doc);
  await vscode.extensions.getExtension("radoslav-sandov.prpl-lang").activate();
  const source = doc.getText();
  await fields(editor, source, ["station", "count", "online"], "city");
  await types(editor, source);
  const symbols = await vscode.commands.executeCommand("vscode.executeDocumentSymbolProvider", doc.uri);
  assert.ok(symbols.some(symbol => symbol.name === "Reading" && symbol.kind === vscode.SymbolKind.Struct));
  const renamed = source.replace("station: text", "city: text");
  await fields(editor, renamed, ["city", "count", "online"], "station");
  await replace(editor, renamed + "\nprint(row.station)");
  const errors = () => vscode.languages.getDiagnostics(doc.uri).filter(d => d.severity === vscode.DiagnosticSeverity.Error);
  await until("Expected a missing-field diagnostic", () => errors().some(d => /no field '?station/.test(d.message)));
  await replace(editor, renamed.replaceAll("station", "city") + "\nprint(row.city)");
  await until("The field diagnostic persisted after correction", () => errors().length === 0);
  await spelling(editor);
  await immutableBinding(editor);
  await starter(folder);
  await debuggerSelection(vscode.workspace.workspaceFolders[0]);
  fs.writeFileSync(process.env.PRPL_VSCODE_RECEIPT, "editor and debugger passed\n", {flag: "wx"});
};
