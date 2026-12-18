"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { resolveCompiler } = require("../../editors/vscode-prpl/compiler-path");

const temp = fs.mkdtempSync(path.join(os.tmpdir(), "prpl-editor-"));
try {
  const project = path.join(temp, "project");
  const other = path.join(temp, "second-project");
  const installed = path.join(temp, "project-tools");
  const links = path.join(temp, "links");
  const name = process.platform === "win32" ? "prpl.exe" : "prpl";
  for (const dir of [project, other, installed, links]) fs.mkdirSync(dir);
  for (const dir of [project, other, installed]) {
    fs.writeFileSync(path.join(dir, name), "fixture", { mode: 0o755 });
  }
  fs.symlinkSync(path.join(other, name), path.join(links, name));
  const roots = [project, other];
  const settings = { workspaceValue: path.join(project, name), workspaceFolderValue: path.join(other, name) };
  const unsafe = ["", ".", "target/debug", project, other, links].join(path.delimiter);
  assert.throws(() => resolveCompiler(settings, roots, unsafe));
  const search = unsafe + path.delimiter + installed;
  assert.equal(resolveCompiler(settings, roots, search), fs.realpathSync(path.join(installed, name)));
  for (const pin of ["target/debug/prpl", path.join(temp, "missing"), installed]) {
    assert.throws(() => resolveCompiler({ globalValue: pin }, roots, search));
  }
  const pin = path.join(project, name);
  assert.equal(resolveCompiler({ globalValue: pin }, roots, ""), fs.realpathSync(pin));
} finally {
  fs.rmSync(temp, { recursive: true, force: true });
}
