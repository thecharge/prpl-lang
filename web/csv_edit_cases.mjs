import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");
const guide = read("../docs/guides/typed-csv.md");
export const source = read("../examples/typed_files/csv_rows/main.prpl");
assert.equal(guide.match(/^```prpl\n([\s\S]*?)^```$/m)?.[1], source);
const prompts = [...guide.matchAll(/Type `([^`]+)`/g)].map(match => match[1]);
assert.deepEqual(prompts, ["row.", "station.upp", "row.", "city.upp", "label.upp"]);
export const prefix = prompts[1].split(".")[1];

export const fields = [["station", "text"], ["count", "int"], ["online", "bool"]];
export const alias = source.replace("station, count", "station: label, count");
export const corrected = alias.replace("= station\n", "= label\n");
export const renamed = source.replace("station: text", "city: text");
export const repaired = renamed.replaceAll("station", "city");

export function expectedBindings(text, local) {
  const names = ["contents", "document", "checked", "rows", "row", local, "count", "online",
    "name", "total", "active", "bad", "result"];
  const declarations = [...text.matchAll(/^\s*let (\w+)|^let \{ ([^}]+) \}/gm)];
  const bindings = declarations.flatMap(match => {
    const locals = match[1] ? [match[1]] : match[2].split(", ").map(field => field.split(": ").at(-1));
    return locals.map(name => {
      const offset = match.index + match[0].lastIndexOf(name);
      const start = Buffer.byteLength(text.slice(0, offset));
      return { name, span: { start, end: start + Buffer.byteLength(name) } };
    });
  });
  assert.deepEqual(bindings.map(binding => binding.name), names);
  return bindings;
}
