// Generate the file in bounded chunks and calculate the oracle from the integer source.
import {openSync, closeSync, copyFileSync, mkdirSync, writeFileSync, writeSync, readFileSync} from "node:fs";
import {spawn} from "node:child_process";
import {once} from "node:events";
import {dirname, resolve} from "node:path";
import {createHash} from "node:crypto";
import assert from "node:assert/strict";
import {residentKiB} from "../vector_db/socket.mjs";

const positional = [];
let outFlag = null;
for (let i = 2; i < process.argv.length; i++) {
  if (process.argv[i] === "--out") {
    outFlag = process.argv[++i];
    assert.ok(outFlag, "--out requires a path");
  } else {
    positional.push(process.argv[i]);
  }
}
const [folder, compiler] = positional.map(p=>resolve(p));
assert.ok(folder && compiler, "usage: node measure.mjs <folder> <compiler> [--out <path>]");
const gauntletOut = outFlag
  ? resolve(outFlag)
  : (process.env.PRPL_GAUNTLET_ETL_OUT
      ? resolve(process.env.PRPL_GAUNTLET_ETL_OUT)
      : (process.env.PRPL_GAUNTLET_RUN_DIR ? resolve(process.env.PRPL_GAUNTLET_RUN_DIR, "etl.json") : null));
function generate(count) {
  const sums = new Map();
  const file = openSync(resolve(folder,"stations.txt"),"w");
  let chunk = "";
  try {
    for(let i=0; i<count; ++i) {
      const station = "Gauge"+String(i%128).padStart(3,"0");
      const value = (i*37 % 1999)-999;
      const stats = sums.get(station) ?? {min:value,max:value,total:0,count:0};
      stats.min = Math.min(stats.min,value);
      stats.max = Math.max(stats.max,value);
      stats.total += value;
      ++stats.count;
      sums.set(station,stats);
      chunk += station+";"+(value/10).toFixed(1)+"\n";
      if (chunk.length>=65536 || i+1===count) {
        assert.equal(writeSync(file,chunk),chunk.length);
        chunk = "";
      }
    }
  } finally { closeSync(file); }
  return [...sums].map(([key,s])=>
    [key,s.min,Math.trunc(s.total/s.count),s.max,s.total,s.count].join(";")+"\n"
  ).join("")+"warning Port, East\n";
}

async function measure(name, rows, expected, binary, args, workers) {
  const start = performance.now();
  const proc = spawn(binary,[...args,"stations.txt","log.csv"],{
    cwd:folder,stdio:["ignore","pipe","pipe"],env:{...process.env,PRPL_THREADS:String(workers)}
  });
  let output="", error="";
  proc.stdout.on("data",chunk=>{output+=chunk;});
  proc.stderr.on("data",chunk=>{error+=chunk;});
  const samples = [];
  const timer = setInterval(()=>{
    try {
      const status = readFileSync("/proc/"+proc.pid+"/status","utf8");
      if (status.includes("VmRSS:")) samples.push(residentKiB(status));
    } catch (e) { if(e.code !== "ENOENT") throw e; }
  },2);
  const [code] = await once(proc,"close").finally(()=>clearInterval(timer));
  assert.equal(code,0,error.slice(0,320));
  assert.equal(error,"");
  assert.equal(output,expected);
  assert.ok(samples.length > 1);
  const peakKiB = Math.max(...samples);
  const row = {name, rows, workers, seconds:(performance.now()-start)/1000,peakKiB,
    finalKiB:samples.at(-1),sha256:createHash("sha256").update(output).digest("hex")};
  console.log(JSON.stringify(row));
  return row;
}
const expected = generate(100000);
const native = resolve(folder,"etl");
const results = [await measure("C11",100000,expected,native,[],8),
  await measure("VM",100000,expected,compiler,["run","--vm","main.prpl","--"],1)];
assert.equal(results[0].sha256,results[1].sha256);
copyFileSync(resolve(folder,"stations.txt"),resolve(folder,"short.txt"));
const full = generate(10000000);
for (const workers of [1,8,16]) {
  results.push(await measure("C11",10000000,full,native,[],workers));
}
writeFileSync(resolve(folder,"etl.json"),JSON.stringify(results,null,2));
if (gauntletOut) {
  mkdirSync(dirname(gauntletOut), {recursive: true});
  const compilerSha256 = createHash("sha256").update(readFileSync(compiler)).digest("hex");
  const receipt = {
    suite: "etl_1brc",
    run_id: process.env.PRPL_GAUNTLET_RUN_ID ?? null,
    compiler_sha256: compilerSha256,
    results,
  };
  writeFileSync(gauntletOut, JSON.stringify(receipt, null, 2) + "\n");
}
for (const row of results.slice(2)) {
  assert.equal(row.sha256,"a4438684c4d0c405cb9190618d4b547c29e9be66dead5a0027003f4ebffd030a");
  assert.ok(row.peakKiB < 16384 && row.seconds < 2, JSON.stringify(row));
}
