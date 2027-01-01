// Feed the same typed payload to one long-lived process per engine.
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {once} from "node:events";
import {mkdirSync, readFileSync, writeFileSync} from "node:fs";
import {createHash} from "node:crypto";
import {dirname, resolve} from "node:path";
import {initSync, prpl_run_vm} from "../../web/pkg/prpl_wasm_web.js";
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
assert.ok(folder && compiler, "usage: node compare.mjs <folder> <compiler> [--out <path>]");
const gauntletOut = outFlag
  ? resolve(outFlag)
  : (process.env.PRPL_GAUNTLET_EDGE_OUT
      ? resolve(process.env.PRPL_GAUNTLET_EDGE_OUT)
      : (process.env.PRPL_GAUNTLET_RUN_DIR ? resolve(process.env.PRPL_GAUNTLET_RUN_DIR, "edge.json") : null));
const repetitions = 100;
const file = "readings.json";
const source = readFileSync("examples/wasm_edge/main.prpl","utf8");
const fixture = ["station,value"];
let sum = 0;
for (let i=0; i<4096; ++i) {
  const name = "region," + String(i).padStart(6,"0") + "x".repeat(220);
  const reading = i % 997 - 400;
  fixture.push('"' + name + '",' + reading);
  sum += reading;
}
const raw = JSON.stringify({sequence:7,readings:fixture.join("\n")+"\n"});
assert.ok(raw.length < 2**20);
const payload = raw.padEnd(2**20);
const expected = "7,4096,"+sum+"\n";
writeFileSync(resolve(folder,file),payload);
writeFileSync(resolve(folder,"main.prpl"),source);
writeFileSync(resolve(folder,"pkg.toml"),readFileSync("examples/wasm_edge/pkg.toml"));

async function processRun(name, command, args) {
  const start = performance.now();
  const child = spawn(command,[...args,...Array(repetitions).fill(file)],{cwd:folder,stdio:["ignore","pipe","pipe"]});
  let output = "", errors = "";
  const samples = [];
  child.stdout.on("data", data=>{output+=data;});
  child.stderr.on("data", data=>{errors+=data;});
  const timer = setInterval(()=>{
    try {
      const status = readFileSync("/proc/"+child.pid+"/status","utf8");
      if (status.includes("VmRSS:")) samples.push(residentKiB(status));
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
  },2);
  const [code] = await once(child,"exit").finally(()=>clearInterval(timer));
  assert.equal(code,0,errors.slice(0,200));
  assert.equal(errors,"");
  assert.equal(output,expected.repeat(repetitions));
  assert.ok(samples.length > 10);
  const peakKiB = Math.max(...samples);
  const row = {name,requests:repetitions,elapsed_ms:performance.now()-start,peakKiB,
    firstDecileKiB:samples[Math.floor(samples.length/10)],finalKiB:samples.at(-1)};
  console.log(JSON.stringify(row));
  assert.ok(peakKiB < 64*1024);
  return row;
}

function browserRun() {
  const wasm = initSync({module:readFileSync("web/pkg/prpl_wasm_web_bg.wasm")});
  const files = JSON.stringify({[file]:payload});
  const args = JSON.stringify([file]);
  const start = performance.now();
  const pages = [];
  for (let i=0;i<repetitions;++i) {
    const result = JSON.parse(prpl_run_vm(source,"main.prpl",2,files,args,"",false));
    assert.equal(result.exit_code,0,result.stderr);
    assert.equal(result.stdout,expected);
    pages.push(wasm.memory.buffer.byteLength/65536);
  }
  const row = {name:"Browser WASM VM",requests:repetitions,elapsed_ms:performance.now()-start,
    warmPages:pages[9],finalPages:pages.at(-1),maxPages:Math.max(...pages)};
  console.log(JSON.stringify(row));
  assert.ok(pages.slice(9).every(n=>n===pages[9]));
  return row;
}
const results = [await processRun("C11",resolve(folder,"edge"),[]),
  await processRun("VM",compiler,["run","--vm","main.prpl","--"]), browserRun()];
writeFileSync(resolve(folder,"edge.json"),JSON.stringify({inputBytes:payload.length,expected,results},null,2));
if (gauntletOut) {
  mkdirSync(dirname(gauntletOut), {recursive: true});
  const compilerSha256 = createHash("sha256").update(readFileSync(compiler)).digest("hex");
  const receipt = {
    suite: "wasm_edge",
    run_id: process.env.PRPL_GAUNTLET_RUN_ID ?? null,
    compiler_sha256: compilerSha256,
    inputBytes: payload.length,
    expected,
    results,
  };
  writeFileSync(gauntletOut, JSON.stringify(receipt, null, 2) + "\n");
}
