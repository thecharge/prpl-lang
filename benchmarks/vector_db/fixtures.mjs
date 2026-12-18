// Independent benchmark inputs and exhaustive ground truth. Never imported by the server.
import {mkdir, readFile, writeFile, copyFile} from "node:fs/promises";
import {join} from "node:path";
import {createHash} from "node:crypto";

const root = process.argv[2];
const registry = join(root, "datasets", "datasets.json");
const datasets = JSON.parse(await readFile(registry));
function vectors(dimension, count, label) {
  return Array.from({length: count}, (_, row) => {
    const bytes = createHash("sha256").update(`${dimension}/${label}/${row}`).digest();
    return Array.from({length: dimension}, (_, i) => bytes.readInt32LE(i * 4) / 2147483648);
  });
}
function cosine(a, b) {
  return a.reduce((sum, value, i) => sum + value * b[i], 0) / (Math.hypot(...a) * Math.hypot(...b));
}
function nearest(points, query) {
  return points.map((point, id) => ({id, score: cosine(point, query)}))
    .sort((a, b) => b.score - a.score || a.id - b.id).slice(0, 10).map(item => item.id);
}
for (const dimension of [5, 7]) {
  const name = `prpl-cosine-${dimension}d`;
  const path = join(root, "datasets", name);
  await mkdir(path, {recursive: true});
  const points = vectors(dimension, 128, "point");
  const queries = vectors(dimension, 32, "query");
  const neighbours = queries.map(query => nearest(points, query));
  for (const [file, rows] of Object.entries({vectors: points, queries, neighbours})) {
    await writeFile(join(path, file + ".jsonl"), rows.map(row => JSON.stringify(row)).join("\n") + "\n");
  }
  if (!datasets.some(row => row.name === name)) {
    datasets.push({name, path: name, vector_size: dimension, distance: "cosine", type: "jsonl"});
  }
}
await writeFile(registry, JSON.stringify(datasets, null, 2) + "\n");
await copyFile(new URL("prpl-single-node.json", import.meta.url), join(root, "experiments/configurations/prpl-single-node.json"));
