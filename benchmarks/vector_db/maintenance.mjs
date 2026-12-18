import assert from "node:assert/strict";
import {server, send} from "./socket.mjs";

const log = await server(process.argv.slice(2),async port=>{
  const path = "/work";
  assert.equal(await send(port,"POST",path,"",201),path.length);
},String,0,null);
assert.match(log,/invalid work rejected/);
console.log("An invalid maintenance result stopped the listener.");
