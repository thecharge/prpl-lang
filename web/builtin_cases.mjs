// CLI, WASI and IDE tests consume the same independently specified fixture results.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const guide = readFileSync(new URL("../docs/guides/stdlib-reference.md", import.meta.url), "utf8");
export const sources = [...guide.matchAll(/^### `(\w+)`$/gm)].map(([,name]) => {
  const source = readFileSync(new URL("../tests/language/builtins/" + name + ".prpl", import.meta.url), "utf8");
  const header = key => source.split("\n").find(line => line.startsWith("// " + key + ": "))?.slice(key.length + 5);
  const files = header("input") === undefined ? {} : { "input.txt": header("input") };
  const environment = header("environment") ? Object.fromEntries([header("environment").split("=")]) : {};
  const stdin = header("stdin") ? [header("stdin")] : [];
  const written = header("output-file") ? { [header("output-file")]: JSON.parse(header("contents")) } : {};
  const expected = [...source.matchAll(/^\/\/ expect: (.*)$/gm)].map(match => match[1] + "\n").join("");
  const hosted = [files, environment, stdin, written].some(values => Object.keys(values).length > 0);
  return {name, source, hosted, invalid: header("reject"), options:{level:3, files, environment, stdin}, written, expected, proof:header("command") === "prove"};
});
assert.ok(sources.length && sources.length === guide.match(/^### /gm).length);
