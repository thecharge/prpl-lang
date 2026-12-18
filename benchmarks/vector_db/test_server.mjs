import {server, send} from "./socket.mjs";
import assert from "node:assert/strict";

async function collection(port, size) {
  const name = "vectors_" + size;
  const path = "/collections/" + name;
  const points = path + "/points";
  async function call(method, route, body, status = 200) {
    const data = await send(port, method, route, body ? JSON.stringify(body) : "", status);
    assert.ok(Number.isFinite(data.time) && data.time >= 0);
    if (status === 200) assert.equal(data.status, "ok");
    else assert.ok(data.status.error);
    return data.result;
  }
  const vectors = {size, distance:"Dot"};
  await call("PUT", path, {vectors:{...vectors, distance:"Unknown"}}, 400);
  await call("PUT", path, {vectors});
  await call("PUT", path, {vectors}, 409);
  assert.deepEqual((await call("GET", "/collections")).collections, [{name}]);
  const id = "13f31648-9e90-42e6-9965-c77a10b79be1";
  const vector = Array(size).fill(0.5);
  const payload = {label:"🌍"};
  const doc = {points:[{id, vector, payload}]};
  await call("PUT", points + "?wait=true", doc, 501);
  await call("PUT", points, doc);
  await call("PUT", points, {batch:{ids:[2,3],vectors:[vector,[1]]}}, 400);
  assert.equal((await call("GET",path)).points_count, 1);
  await call("PUT", points, {batch:{ids:[2],vectors:[Array(size).fill(0.25)],payloads:[{label:"second"}]}});
  const search = (params) => call("POST",points+"/search",{vector,...params});
  const hits = await search({limit:2,with_payload:true,with_vector:true,params:{hnsw_ef:8}});
  assert.deepEqual(hits.map(hit => hit.id), [id,2]);
  assert.deepEqual(hits[0].payload,payload);
  assert.deepEqual(hits[0].vector,vector);
  assert.equal(hits[0].score, size/4);
  const query = await call("POST",points+"/query",{query:{nearest:vector},params:{exact:true},limit:1,offset:1});
  assert.equal(query.points[0].id,2);
  assert.equal(query.points[0].score,size/8);
  assert.deepEqual(await search({offset:5}),[]);
  assert.deepEqual((await search({score_threshold:size/4})).map(hit => hit.id),[id]);
  assert.deepEqual((await search({filter:{}})).map(hit => hit.id),[id,2]);
  await call("POST",points+"/search",{vector,filter:{must:[{key:"unknown",match:{value:1}}]}},400);
  await call("DELETE",path);
  await call("GET",path,null,404);
  await call("PUT",path,{vectors});
  // Both raw vectors map to the same signed code. Only exact reranking can separate them.
  await call("PUT",points,{points:[{id:1, vector:Array(size).fill(0.5001)},
                                   {id:2, vector:Array(size).fill(0.5002)}]});
  const rerank = oversampling => ({limit:1, params:{hnsw_ef:8, quantization:{oversampling}}});
  await call("POST",points+"/search",{vector,...rerank(0.5)},400);
  assert.equal((await search(rerank(1.0)))[0].id,1);
  assert.equal((await search(rerank(2.0)))[0].id,2);
  assert.equal((await search({limit:1,params:{exact:true}}))[0].id,2);
  await call("PUT",points,{points:[{id:3,vector:Array(size).fill(0.5003)}]});
  assert.equal((await search(rerank(2.0)))[0].id,2);
  assert.equal((await search({limit:1}))[0].id,3);
  await call("DELETE",path);
  const repeated = [1,...Array(size-1).fill(0)];
  const isolated = [0,1,...Array(size-2).fill(0)];
  await call("PUT",path,{vectors:{size,distance:"Cosine"},hnsw_config:{m:4,ef_construct:24}});
  const cluster = Array.from({length:33},(_,id)=>({id,vector:repeated}));
  await call("PUT",points,{points:[...cluster,{id:33,vector:isolated}]});
  for (const id of [null,0,7,32]) {
    if (id!==null) await call("PUT",points,{points:[{id,vector:repeated.map(v=>-v)}]});
    const params = {exact:false,hnsw_ef:64};
    const hits = await call("POST",points+"/search",{vector:isolated,limit:1,params});
    const query = await call("POST",points+"/query",{query:isolated,limit:1,params});
    for (const results of [hits,query.points]) {
      assert.equal(results[0].id,33);
      assert.equal(results[0].score,1);
    }
  }
  await call("DELETE",path);
  console.log(size+"D outlier reachable through both HNSW routes after three replacements.");
}
await server([...process.argv.slice(2),"--port"],async port => {
  for (const width of [5,7]) await collection(port,width);
});
console.log("5D and 7D collection, batch, query and projection tests passed.");
