// Run inside a disposable benchmark checkout. Accept only this run's outputs.
import assert from "node:assert/strict";
import {readFile, readdir, stat} from "node:fs/promises";
import {join} from "node:path";
const [root, engine, since] = process.argv.slice(2);
const results = join(root,"results");
const files = await readdir(results);
const rates = [];
for (const d of [5,7]) {
  const name = "prpl-cosine-" + d + "d";
  const dataset = join(root,"datasets",name);
  async function rows(stem, count, width) {
    const lines = (await readFile(join(dataset,stem+".jsonl"),"utf8")).trim().split("\n").map(line => JSON.parse(line));
    assert.equal(lines.length,count);
    assert.ok(lines.every(row => row.length === width && row.every(Number.isFinite)));
    return lines;
  }
  const points = await rows("vectors",128,d);
  const queries = await rows("queries",32,d);
  const truth = await rows("neighbours",32,10);
  for (const [index,query] of queries.entries()) {
    const scores = points.map((point,id) => {
      let similarity = 0;
      for (let i=0;i<d;i++) similarity += (point[i]/Math.hypot(...point))*(query[i]/Math.hypot(...query));
      return {id,similarity};
    });
    scores.sort((a,b) => b.similarity-a.similarity || a.id-b.id);
    assert.deepEqual(truth[index],scores.slice(0,10).map(p => p.id));
  }
  for (const phase of ["upload","search"]) {
    const file = files.filter(f => f.startsWith([engine,name,phase,""].join("-")) && f.endsWith(".json")).sort().at(-1);
    assert.ok(file,"missing "+phase);
    const path = join(results,file);
    assert.ok((await stat(path)).mtimeMs >= Number(since),"stale result");
    const report = JSON.parse(await readFile(path));
    assert.equal(report.params.dataset,name);
    assert.equal(report.params.experiment,engine);
    assert.ok(report.results.total_time > 0);
    if (phase === "upload") {
      assert.ok(report.results.upload_time > 0);
      assert.equal(report.params.hnsw_config.m,8);
      assert.equal(report.params.hnsw_config.ef_construct,32);
    } else {
      assert.equal(report.params.top,10);
      assert.equal(report.params.config.exact,false);
      assert.equal(report.params.config.hnsw_ef,64);
      assert.equal(report.results.mean_precisions,1);
      rates.push(report.results.rps);
      console.log(name, report.results);
    }
  }
}
assert.ok(rates.every(rate => rate >= 1000), "Both datasets must reach 1,000 RPS");
