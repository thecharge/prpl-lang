import assert from "node:assert/strict";
import {qualify100K} from "./qualification.mjs";
import {server,residentKiB,serverStatus} from "./socket.mjs";

assert.equal(residentKiB("Name:\tapplication\nVmRSS:\t1234 kB\n"),1234);
assert.throws(()=>residentKiB("State: Z\nVmHWM: 1422 kB\n"),/live VmRSS/);
assert.equal(serverStatus(2,null,"F008: hidden example (line 3)"),"server exit=2 signal=null fault=F008");
await assert.rejects(server([process.execPath,"-e","console.error('F008: secret-marker');process.exit(2)"],
  async ()=>{await new Promise(resolve=>setTimeout(resolve,300)); residentKiB("State: Z");}),
  error=>error.message==="server exit=2 signal=null fault=F008" && !String(error).includes("secret-marker"));
console.log("Missing live RSS rejected. Server exit code and fault preserved without raw logs.");

// A premature clean exit must never look like a successful signal-driven shutdown.
await assert.rejects(server([process.execPath,"-e","process.exit(0)"],
  async ()=>{await new Promise(resolve=>setTimeout(resolve,300));}),/server exit=0 signal=null/);
await server([process.execPath,"-e","process.on('SIGTERM',()=>process.exit(0));setInterval(()=>{},1000)"],
  async ()=>{await new Promise(resolve=>setTimeout(resolve,300));});

const passing = {parallel:1, ef:64, upload:9.999, uploadAndIndex:39.6, peakKiB:1677721, rps:360, recall:0.997};
const higher = {...passing, ef:128};
const concurrent = {...passing, parallel:100, rps:1270};
const grid = [passing, higher, concurrent, {...concurrent, ef:128}];
qualify100K(grid);
for (const miss of [{upload:10}, {uploadAndIndex:39.61}, {peakKiB:1677722}, {peakKiB:0}, {recall:0.99699},
  {rps:359.99}, {recall:0.98999}, {rps:Infinity}, {uploadAndIndex:120}, {rps:249.99}]) {
  assert.throws(() => qualify100K([{...passing, ...miss}, ...grid.slice(1)]), assert.AssertionError);
}
assert.throws(() => qualify100K(grid.slice(1)), assert.AssertionError);
assert.throws(() => qualify100K([...grid, higher]), assert.AssertionError);
assert.throws(() => qualify100K(grid.map(row =>
  row === concurrent ? {...concurrent, rps:1269.99} : row)), assert.AssertionError);
console.log("100K gate enforces both client counts, upload, indexing, recall, RSS and throughput.");
