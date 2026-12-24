// Both runs use the same local dataset, adapter and search parameters.
import {qualify100K} from "./qualification.mjs";
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {execFileSync,spawn} from "node:child_process";
import {once} from "node:events";
import {mkdir,readFile,readdir,writeFile,stat} from "node:fs/promises";
import {resolve,join} from "node:path";
import {setTimeout as delay} from "node:timers/promises";
import {server,confirmListener,residentKiB} from "./socket.mjs";

const [binary, directory, size, output, perThousand] = process.argv.slice(2);
assert.ok(["100K","1M"].includes(size));
const root = resolve(directory);
if (perThousand !== undefined) assert.ok(size==="100K" && ["1","10","100"].includes(perThousand));
const dataset = perThousand ? "prpl-dbpedia-100k-"+perThousand+"-per-1000" : "dbpedia-openai-"+size+"-1536-angular";
const db = join(root,"datasets",dataset,perThousand ? "" : "dbpedia_openai_"+size);
const image = "qdrant/qdrant@sha256:1005201498cf927d835383d0f918b17d8c9da7db58550f169f694455e42d78f4";
const docker = (...args) => execFileSync("docker",args,{encoding:"utf8"}).trim();
const search_params = [1,100].flatMap(parallel=>[64,128].map(hnsw_ef=>({
  parallel,top:10,config:{exact:false,hnsw_ef,quantization:{rescore:true,oversampling:4}}
})));
const configs = ["prpl","qdrant"].map(engine=>({
  name:engine+"-rest-sq8-m64-ef512",engine:"qdrant_native",connection_params:{timeout:30},
  collection_params:{vectors_config:{on_disk:false},hnsw_config:{m:64,ef_construct:512},
    quantization_config:{scalar:{type:"int8",quantile:0.99,always_ram:true}}},
  upload_params:{parallel:16,batch_size:1024},search_params
}));
async function measure(config,pid) {
  const name = config.name;
  const start = Date.now();
  const env = {PATH:process.env.PATH,OPENBLAS_NUM_THREADS:"1",OMP_NUM_THREADS:"1",
    QDRANT_COLLECTION_NAME:"prpl_review_"+process.pid};
  const runner = spawn(".venv/bin/python",["-u","run.py","--host","127.0.0.1",
    "--engines",name,"--datasets",dataset],{env,cwd:root,stdio:"inherit"});
  let peak = 0;
  let next = start;
  try {
    while (runner.exitCode===null && !runner.signalCode) {
      const status = await readFile("/proc/"+pid+"/status","utf8");
      const rss = residentKiB(status);
      peak = Math.max(peak,rss);
      if (Date.now()>=next) {
        console.log(name,"elapsed seconds",Math.round((Date.now()-start)/1000),"live KiB",rss,"peak KiB",peak);
        next += 30000;
      }
      await delay(50);
    }
    assert.equal(runner.exitCode,0,name+" failed");
  } finally {
    if (runner.exitCode===null && !runner.signalCode) { runner.kill(); await once(runner,"exit"); }
  }
  const results = join(root,"results");
  const reports = [];
  for (const file of await readdir(results)) {
    if (!file.startsWith(name+"-"+dataset+"-") || !file.endsWith(".json")) continue;
    const path = join(results,file);
    if ((await stat(path)).mtimeMs < start) continue;
    const raw = await readFile(path);
    const data = JSON.parse(raw);
    assert.equal(data.params.experiment,name);
    assert.equal(data.params.dataset,dataset);
    assert.ok(data.results.total_time>0);
    reports.push(data);
    await writeFile(join(output,file),raw,{flag:"wx"});
  }
  assert.equal(reports.length,5);
  const upload = reports.find(row=>row.results.upload_time>0);
  assert.equal(upload.params.parallel,16);
  assert.equal(upload.params.batch_size,1024);
  const rows = search_params.map(params=>{
    const report = reports.find(row=>row.params.parallel===params.parallel &&
      row.params.config?.hnsw_ef===params.config.hnsw_ef);
    assert.deepEqual(report.params.config,params.config);
    assert.equal(report.params.top,10);
    const {mean_precisions,rps,mean_time,p95_time,p99_time} = report.results;
    assert.ok(rps>0 && mean_time>0 && p95_time>0 && p99_time>=p95_time && mean_precisions>=0 && mean_precisions<=1);
    return {name,dataset,parallel:params.parallel,ef:params.config.hnsw_ef,peakKiB:peak,
      upload:upload.results.upload_time,uploadAndIndex:upload.results.total_time,mean_time,p95_time,p99_time,rps,recall:mean_precisions};
  });
  await writeFile(join(output,name+".json"),JSON.stringify(rows,null,2),{flag:"wx"});
  console.table(rows);
  return rows;
}

async function reference() {
  const id = docker("run","--rm","-d","--memory","25000000000","--memory-swap","25000000000",
    "--publish","127.0.0.1:6333:6333","-e","QDRANT__TELEMETRY_DISABLED=true",
    "-e","QDRANT__STORAGE__PERFORMANCE__OPTIMIZER_CPU_BUDGET=8",
    "-e","QDRANT__STORAGE__PERFORMANCE__MAX_SEARCH_THREADS=8",image);
  try {
    assert.equal(docker("port",id,"6333/tcp"),"127.0.0.1:6333");
    for (let attempt=0;attempt<100;attempt++) {
      const response = await fetch("http://127.0.0.1:6333/readyz").catch(()=>null);
      if (response?.ok) break;
      await delay(100);
    }
    const init = docker("inspect","-f","{{.State.Pid}}",id);
    const children = await readFile("/proc/"+init+"/task/"+init+"/children","utf8");
    const matches = [];
    for (const pid of [init,...children.trim().split(/\s+/).filter(Boolean)]) {
      const status = await readFile("/proc/"+pid+"/status","utf8");
      if (/^Name:\s+qdrant$/m.test(status) && /^VmRSS:/m.test(status)) matches.push(pid);
    }
    assert.equal(matches.length,1,"Expected one Qdrant process inside this container");
    assert.ok((await fetch("http://127.0.0.1:6333/readyz")).ok);
    return await measure(configs[1],matches[0]);
  } finally {
    docker("stop","--timeout","5",id);
  }
}

await mkdir(output);
execFileSync("python3",["-B",new URL("runner_integrity.py",import.meta.url).pathname,root],{stdio:"inherit"});
for (const file of ["vectors.npy","tests.jsonl"]) assert.ok((await stat(join(db,file))).isFile());
if (perThousand) {
  const registry = JSON.parse(await readFile(join(root,"datasets/datasets.json")));
  const matches = registry.filter(row=>row.name===dataset);
  assert.deepEqual(matches,[{name:dataset,path:dataset,type:"tar",vector_size:1536,distance:"cosine",schema:{bucket:"int"}}]);
  assert.ok((await stat(join(db,"payloads.jsonl"))).isFile());
}
await writeFile(join(root,"experiments/configurations/prpl-compare.json"),JSON.stringify(configs));
const baseline = await reference();
let candidate;
const trace = size === "100K" && !perThousand ? resolve(output, "stages.jsonl") : null;
if (trace) {
  process.env.PRPL_NODE_ID = randomUUID().replaceAll("-", "");
  process.env.PRPL_OTEL_MODE = "file";
  process.env.PRPL_OTEL_OUT = trace;
}
await server([resolve(binary),"--port"],async(port,pid)=>{
  await confirmListener(pid,port);
  candidate = await measure(configs[0],pid);
},String,6333);
if (trace) {
  const script = new URL("stage_times.py", import.meta.url).pathname;
  const summary = execFileSync("python3", ["-B", script, trace, process.env.PRPL_NODE_ID], {encoding:"utf8"});
  await writeFile(join(output, "stages.txt"), summary, {flag:"wx"});
  process.stdout.write(summary);
  console.table([...baseline, ...candidate]);
}
const scoreboard = [];
for (const target of [0.95,0.99]) {
  for (const parallel of [1,100]) {
    for (const rows of [baseline,candidate]) {
      const matches = rows.filter(row=>row.parallel===parallel && row.recall>=target);
      const best = matches.sort((a,b)=>b.rps-a.rps)[0];
      assert.ok(best,rows[0].name+" missed recall "+target+" at parallel "+parallel);
      scoreboard.push({target,...best});
    }
  }
}
await writeFile(join(output,"scoreboard.json"),JSON.stringify(scoreboard,null,2),{flag:"wx"});
console.table(scoreboard);
if (size === "100K" && !perThousand) qualify100K(candidate);
