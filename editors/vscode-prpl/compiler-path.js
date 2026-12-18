"use strict";

const fs = require("node:fs");
const path = require("node:path");
const messages = require("./messages");

function executable(file) {
  if (!path.isAbsolute(file)) return undefined;
  try {
    const resolved = fs.realpathSync(file);
    fs.accessSync(resolved, fs.constants.X_OK);
    return fs.statSync(resolved).isFile() ? resolved : undefined;
  } catch {
    return undefined;
  }
}

function inside(root, file) {
  const relative = path.relative(root, file);
  return relative !== ".." && !relative.startsWith(".." + path.sep) && !path.isAbsolute(relative);
}

function resolveCompiler(setting, folders, searchPath = process.env.PATH || "") {
  const pin = setting?.globalValue;
  if (pin !== undefined && pin !== "prpl") {
    const selected = executable(pin);
    if (selected) return selected;
    throw new Error(messages.invalidCompiler);
  }
  const roots = folders.flatMap(folder => [folder, fs.realpathSync(folder)]);
  const name = process.platform === "win32" ? "prpl.exe" : "prpl";
  for (const dir of searchPath.split(path.delimiter).filter(path.isAbsolute)) {
    const candidate = path.join(dir, name);
    const selected = executable(candidate);
    if (selected && !roots.some(root => inside(root, candidate) || inside(root, selected))) return selected;
  }
  throw new Error(messages.invalidCompiler);
}

module.exports = { resolveCompiler };
