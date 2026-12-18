// Verify the public snapshot metadata against the actual durable operations.
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {readdir, mkdir, mkdtemp, readFile, rename, rm, symlink, unlink, writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {setTimeout as delay} from "node:timers/promises";
import {dial, server, send} from "./socket.mjs";

const folder = await mkdtemp(join(tmpdir(), "prpl-archives-"));
const root = join(folder, "storage");
const secret = join(folder, "key");
const args = port => [String(port), "--storage", root, "--api-key-file", secret];
const command = [...process.argv.slice(2), "--port"];
const collection = "/collections/records";
const endpoint = collection + "/snapshots";
const all = "/snapshots";
let saved, full;
function request(port) {
  return async (method, path, body = {}, status = 200) =>
    (await send(port, method, path, JSON.stringify(body), status)).result;
}
async function inspect(meta, name, count) {
  assert.match(meta.name, /^backup-\d+\.snapshot$/);
  const bytes = await readFile(join(root, meta.name));
  assert.equal(bytes.length, meta.size);
  assert.equal(createHash("sha256").update(bytes).digest("hex"), meta.checksum);
  assert.ok(Math.abs(Date.parse(meta.creation_time) - Date.now()) < 30000);
  assert.doesNotMatch(bytes.toString(), /private-test-key|api-key/i);
  const [seal, manifest, ...lines] = bytes.toString().trimEnd().split("\n");
  const digest = line => createHash("sha256").update(line).digest("hex");
  assert.equal(digest(manifest), seal);
  const header = JSON.parse(manifest);
  assert.deepEqual(lines.map(digest), header.hashes);
  const ops = lines.map(line => JSON.parse(line));
  assert.equal(header.collection, name);
  assert.equal(header.operations, count);
  assert.equal(ops.length, count);
  if (name) assert.ok(ops.every(op => op.path.split("/")[2] === name));
}
async function create(port) {
  const call = request(port);
  await call("POST", endpoint, {}, 404);
  for (const path of [collection, collection + "_keep"]) {
    await call("PUT", path, {vectors:{size:5, distance:"Cosine"}});
    await call("PUT", path + "/points?wait=true", {points:[{id:7, vector:[1,2,3,4,5], payload:{name:path}}]});
  }
  saved = await call("POST", endpoint);
  await inspect(saved, "records", 2);
  await call("POST", collection + "/points/delete?wait=true", {points:[7]});
  await call("PUT", collection + "_keep/index?wait=true", {field_name:"name",field_schema:"keyword"});
  full = await call("POST", all);
  await inspect(full, "", 6);
  await inspect(saved, "records", 2);
}
async function download(port, prefix, meta) {
  const path = join(root, meta.name);
  const bytes = await readFile(path);
  const url = "http://127.0.0.1:" + port + prefix + "/" + meta.name;
  const call = () => fetch(url, {headers:{"api-key":"private-test-key"}, signal:AbortSignal.timeout(10000)});
  const response = await call();
  assert.equal(response.status, 200);
  assert.equal(response.headers.get("content-type"), "application/octet-stream");
  assert.equal(Number(response.headers.get("content-length")), bytes.length);
  assert.deepEqual(Buffer.from(await response.arrayBuffer()), bytes);
  await rename(path, path + ".original");
  await symlink(secret, path);
  const invalid = await call();
  assert.equal(invalid.status, 404);
  assert.doesNotMatch(await invalid.text(), /private-test-key/);
  await unlink(path);
  bytes[0] ^= 1;
  await writeFile(path, bytes);
  assert.equal((await call()).status, 409);
  await rename(path + ".original", path);
  assert.equal((await call()).status, 200);
}

async function restore(port) {
  const call = request(port);
  const route = endpoint + "/recover";
  const location = "file://" + join(root, saved.name);
  const check = {location, priority:"snapshot", checksum:saved.checksum};
  await call("PUT", route, {...check, location:"file://" + secret}, 400);
  await call("PUT", route, {...check, priority:"replica"}, 400);
  await call("PUT", route, {...check, checksum:"0".repeat(64)}, 400);
  const damaged = join(root, "bad.snapshot");
  const original = await readFile(join(root, saved.name), "utf8");
  const corrupt = original.replace("1,2,3,4,5", "1,2,3,4,6");
  assert.notEqual(corrupt, original);
  for (const data of [corrupt,original.slice(0,-1),original.replace('"sequence":2', '"sequence":9')]) {
    assert.notEqual(data, original);
    await writeFile(damaged, data);
    await call("PUT", route, {location:"file://" + damaged}, 400);
  }
  assert.equal((await call("GET", collection)).points_count, 0);
  assert.equal((await call("GET", collection + "_keep")).points_count, 1);
  assert.equal(await call("PUT", route, check), true);
  assert.equal((await call("GET", collection + "/points/7")).payload.name, collection);
  await call("DELETE", collection);
  assert.equal(await call("PUT", route, {location}), true);
}

async function interruptUpload(port,pid) {
  const client = await dial(port);
  client.on("error",error=>assert.equal(error.code,"ECONNRESET"));
  try {
    client.write(["POST "+endpoint+"/upload HTTP/1.1","Host: localhost","api-key: private-test-key",
      "Content-Type: multipart/form-data; boundary=archive","Content-Length: 1048576","",
      "--archive",'Content-Disposition: form-data; name="snapshot"; filename="input"',"","x".repeat(65536)].join("\r\n"));
    for (let attempt=0;attempt<200;attempt++) {
      const file = (await readdir(root)).find(name=>name.startsWith(".prpl-upload-"));
      if (file && (await readFile(join(root,file))).length > 0) {
        process.kill(pid,"SIGKILL");
        return;
      }
      await delay(10);
    }
    assert.fail("Server never staged the incomplete upload");
  } finally {
    client.destroy();
  }
}

async function delayedUpload(port,route) {
  const client = await dial(port);
  let premature = false;
  const early = () => { premature = true; };
  client.once("readable",early);
  const part = ["--archive",'Content-Disposition: form-data; name="snapshot"; filename="input"',"","x"].join("\r\n");
  const trailer = "y".repeat(32768)+"\r\n--archive--\r\n";
  try {
    client.write(["POST "+route+" HTTP/1.1","Host: localhost","api-key: private-test-key",
      "Content-Type: multipart/form-data; boundary=archive","Content-Length: "+(part.length+trailer.length),"",part].join("\r\n"));
    await delay(150);
    client.off("readable",early);
    assert.equal(premature,false,"storage rejection raced the body");
    client.end(trailer);
    let response = "";
    for await (const data of client) response += data;
    assert.match(response,/^HTTP\/1.1 500 /);
    assert.doesNotMatch(response,/private-test-key/);
  } finally {
    client.destroy();
  }
}

async function upload(port) {
  await request(port)("GET",collection);
  assert.equal((await readdir(root)).some(path=>path.startsWith(".prpl-upload-")),false);
  assert.equal(await readFile(join(root,".upload-user"),"utf8"),"keep");
  console.log("Restart removed the interrupted upload and preserved the unrelated file.");
  const call = request(port);
  await call("DELETE", collection);
  const bytes = await readFile(join(root, saved.name));
  const route = endpoint + "/upload?priority=snapshot&checksum=" + saved.checksum;
  await call("POST", route, {upload:join(root,saved.name)}, 400);
  const post = async (data, status) => {
    const body = new FormData();
    body.append("snapshot", new Blob([data]), "../../head");
    const result = await fetch("http://127.0.0.1:" + port + route, {
      method:"POST", headers:{"api-key":"private-test-key"}, body
    });
    const text = await result.text();
    assert.equal(result.status, status, text);
    if (status === 200) assert.equal(JSON.parse(text).result, true);
  };
  const offline = join(folder,"offline");
  await rename(root,offline);
  try {
    await delayedUpload(port,route);
    await post(bytes, 500);
  } finally {
    await rename(offline,root);
  }
  await post(bytes, 200);
  bytes[bytes.length - 10] ^= 1;
  await post(bytes, 400);
  assert.equal((await call("GET", collection + "/points/7")).payload.name, collection);
  assert.equal((await readdir(root)).some(path => path.startsWith(".prpl-upload-")), false);
  console.log("Multipart restore recreated a missing collection and rejected a corrupt upload without changing its point.");
}

async function cold(port) {
  const call = request(port);
  assert.equal((await call("GET", collection)).points_count, 0);
  const neighbor = collection + "_keep";
  assert.equal((await call("GET", neighbor)).points_count, 1);
  assert.equal((await call("GET", neighbor)).payload_schema.name.data_type, "keyword");
  const filter = {must:[{key:"name",match:{value:neighbor}}]};
  assert.equal((await call("POST", neighbor + "/points/count", {filter})).count, 1);
  assert.equal((await call("GET", neighbor + "/points/7")).payload.name, neighbor);
}

async function verify(port) {
  const call = request(port);
  for (const [prefix, meta] of [[endpoint, saved], [all, full]]) {
    assert.deepEqual(await call("GET", prefix), [meta]);
    await download(port, prefix, meta);
    await call("DELETE", prefix + "/../head", {}, 404);
    await call("DELETE", prefix + "/" + meta.name);
    assert.deepEqual(await call("GET", prefix), []);
    await assert.rejects(readFile(join(root,meta.name)), {code:"ENOENT"});
    await call("DELETE", prefix + "/" + meta.name, {}, 404);
  }
  assert.equal((await call("GET", collection)).points_count, 1);
  assert.equal((await call("GET", collection + "_keep")).points_count, 1);
}
try {
  await mkdir(root);
  await writeFile(secret, "private-test-key", {mode:0o600});
  await writeFile(join(root, "head"), "0");
  await server(command, create, args);
  const clean = join(folder, "empty");
  await mkdir(clean);
  const backup = join(root, full.name);
  const coldArgs = port => [String(port), "--storage", clean, "--storage-snapshot", backup, "--api-key-file", secret];
  await server(command, cold, coldArgs);
  await server(command, cold, port => [String(port), "--storage", clean, "--api-key-file", secret]);
  console.log("Cold boot and ordinary restart recovered two collections, a deletion, a payload and a keyword index.");
  await server(command, restore, args);
  await writeFile(join(root,".upload-user"),"keep");
  await server(command, interruptUpload, args, 0, "SIGKILL");
  assert.ok((await readdir(root)).some(path=>path.startsWith(".prpl-upload-")));
  await server(command, upload, args);
  await server(command, verify, args);
  console.log("Collection and node archives: SHA-256, journal isolation, file recovery, rollback, restart, download, symlink rejection, corruption detection and deletion passed.");
} finally {
  await rm(folder, {recursive:true, force:true});
}
