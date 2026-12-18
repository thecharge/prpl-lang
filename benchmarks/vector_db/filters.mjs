import {server,send} from "./socket.mjs";
import {createHash} from "node:crypto";
import assert from "node:assert/strict";

const query = [0.2,0.3,0.1,0.5,0.6];
function point(id) {
  const digest = createHash("sha256").update("payload/"+id).digest();
  return {id,vector:query.map((_,i)=>digest.readInt32LE(i*4)/2147483648),
    payload:{city:id%2 ? "Riga" : "Oslo",age:id,price:id/4}};
}
async function invalidExclusions(call, rows) {
  const read = async () => (await call("POST","/points/scroll",
    {limit:rows.length,with_payload:true,with_vector:true})).points;
  const before = await read();
  assert.equal(before.length, rows.length);
  for (const condition of [
    {key:"age",match:{value:"20"}}, {key:"city",match:{value:1}},
    {key:"price",match:{value:false}}, {key:"age",range:{gt:5,bad:42}},
    {key:"age",match:{value:20},unknown:true}, {key:"age",match:{value:20,except:[5]}},
    {key:"age",match:{value:20},range:{gt:10}}, null, "age",
    {key:"age",range:{gt:null}}, {key:"age",range:{}}, {key:"age",range:{gte:20,lt:null}}
  ]) {
    const filter = {must_not:[condition]};
    await call("POST","/points/count",{filter},400);
    await call("POST","/points/search",{filter,vector:query},400);
    await call("POST","/points/payload/clear",{filter},400);
    await call("POST","/points/delete",{filter},400);
  }
  assert.deepEqual(await read(),before);
  console.log("Invalid exclusions: 48 requests rejected. All points, vectors and payloads unchanged.");
}
async function check(port, threshold) {
  const name = "/collections/filters";
  const call = async (method,url,data,status=200) =>
    (await send(port,method,name+url,JSON.stringify(data),status)).result;
  const rows = Array.from({length:48},(_,id)=>point(id));
  await call("PUT","",{vectors:{size:5,distance:"Cosine"},
    hnsw_config:{m:8,ef_construct:24,full_scan_threshold:threshold}});
  await call("PUT","/points",{points:rows.slice(0,24)});
  for (const [field_name,field_schema] of [["city","keyword"],["age","integer"],["price","float"]]) {
    await call("PUT","/index",{field_name,field_schema});
  }
  await call("PUT","/index",{field_name:"city",field_schema:"integer"},409);
  await call("PUT","/points",{points:rows.slice(24)});
  await invalidExclusions(call,rows);
  const filter = {must:[{key:"age",range:{gte:4,lt:41}}],
    should:[{key:"city",match:{value:"Riga"}},{key:"age",match:{value:6}}],
    must_not:[{key:"price",range:{gt:8.25}}]};
  async function verify() {
    const score = row=>query.reduce((sum,x,i)=>sum+x*row.vector[i],0)/Math.hypot(...row.vector);
    const expected = rows.filter(({payload:p})=>p.age>=4 && p.age<41 &&
      (p.city==="Riga" || p.age===6) && p.price<=8.25).sort((a,b)=>score(b)-score(a)).map(r=>r.id);
    for (const exact of [true,false]) {
      const body = {filter,params:{exact,hnsw_ef:48},limit:24};
      const hits = await call("POST","/points/search",{...body,vector:query});
      assert.deepEqual(hits.map(h=>h.id),expected);
      const result = await call("POST","/points/query",{...body,query});
      assert.deepEqual(result.points.map(h=>h.id),expected);
    }
  }
  await verify();
  rows[5].payload.city="Oslo";
  rows[8].payload.city="Riga";
  await call("PUT","/points",{points:[rows[5],rows[8]]});
  const [removed]=rows.splice(6,1);
  await call("POST","/points/delete",{points:[removed.id]});
  await verify();
  await call("POST","/points/delete",{points:[removed.id]});
  const select = {must:[{key:"age",range:{gte:20,lte:25}}]};
  for (const selector of [{points:[8,-1]},{filter:select,points:[8]},{filter:{unknown:[]}},{}]) {
    await call("POST","/points/payload/clear",selector,400);
    await call("POST","/points/delete",selector,400);
  }
  await verify();
  for (let i=0;i<2;i++) await call("POST","/points/delete",{filter:select});
  rows.splice(rows.findIndex(row=>row.id===20),6);
  assert.equal((await call("POST","/points/count",{})).count,rows.length);
  await verify();
  await call("DELETE","","");
  console.log("Indexed filters matched exhaustive rankings before and after updates. Threshold",threshold);
}
await server([...process.argv.slice(2),"--port"],async port=>{
  for (const threshold of [100,1]) await check(port,threshold);
});
