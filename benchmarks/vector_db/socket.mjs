import {readdir,readFile,readlink} from "node:fs/promises";
// Test transport only. Each test owns a new server and an isolated loopback port.
import {spawn} from "node:child_process";
import {once} from "node:events";
import {connect, createServer} from "node:net";
import {setTimeout as delay} from "node:timers/promises";
import assert from "node:assert/strict";

// The server may exit between reading /proc and sampling memory. Never print raw logs.
export function serverStatus(exitCode,signal,log) {
  const code = log.match(/^(F[0-9]{3}):/m)?.[1];
  return "server exit="+exitCode+" signal="+signal+" fault="+(code ?? "unknown");
}

export function residentKiB(status) {
  const sample = status.match(/^VmRSS:\s+(\d+) kB$/m);
  assert.ok(sample,"server stopped reporting live VmRSS");
  return Number(sample[1]);
}

function running(child) {
  return child.exitCode === null && child.signalCode === null;
}

export async function server(command, test, address = String, requestedPort = 0, expectedSignal) {
  const socket = createServer();
  socket.listen(requestedPort, "127.0.0.1");
  await once(socket, "listening");
  const {port} = socket.address();
  await new Promise(resolve => socket.close(resolve));
  const child = spawn(command[0], [...command.slice(1), ...[address(port)].flat()], {stdio:["ignore","pipe","pipe"]});
  let log = "";
  for (const stream of [child.stdout, child.stderr]) stream.on("data", chunk => { log += chunk; });
  try {
    await test(port, child.pid);
    if (expectedSignal === undefined) {
      // Only a live server may enter harness-initiated shutdown. C11 drains its workers on SIGTERM.
      assert.equal(child.exitCode, null, serverStatus(child.exitCode,child.signalCode,log));
      assert.equal(child.signalCode, null, serverStatus(child.exitCode,child.signalCode,log));
    }
    if (expectedSignal === null && running(child)) {
      await once(child,"exit",{signal:AbortSignal.timeout(5000)});
    }
  } catch (error) {
    await delay(80);
    if (child.exitCode !== null || child.signalCode)
      throw new Error(serverStatus(child.exitCode,child.signalCode,log),{cause:error});
    throw error;
  } finally {
    if (running(child)) {
      const stopped = once(child, "exit");
      child.kill();
      await stopped;
    }
    assert.ok(!/private-test-key|api-key|AddressSanitizer|runtime error:/i.test(log),
      "Unexpected sensitive or sanitizer output. "+serverStatus(child.exitCode,child.signalCode,log));
  }
  if (expectedSignal === undefined) expectedSignal = command.includes("--vm") ? "SIGTERM" : null;
  assert.equal(child.signalCode,expectedSignal,serverStatus(child.exitCode,child.signalCode,log));
  if (expectedSignal === null) assert.equal(child.exitCode,0,serverStatus(child.exitCode,child.signalCode,log));
  return log;
}

export async function dial(port) {
  for (let n = 0; n < 100; ++n) {
    const client = connect(port, "127.0.0.1");
    try {
      await once(client, "connect");
      return client;
    } catch (error) {
      if (error.code !== "ECONNREFUSED" || n === 99) throw error;
      await delay(30);
    }
  }
}

export async function send(...request) {
  return JSON.parse(await sendRaw(...request));
}

export async function sendRaw(port, method, path, body, status, framing) {
  const client = await dial(port);
  client.setEncoding("utf8");
  client.setTimeout(60000, () => client.destroy(new Error("request timed out")));
  const length = framing ?? "Content-Length: " + Buffer.byteLength(body);
  const headers = [method + " " + path + " HTTP/1.1", "Host: localhost", "api-key: private-test-key", length, "", ""];
  client.write(headers.join("\r\n"));
  client.end(body);
  let response = "";
  for await (const chunk of client) response += chunk.toString();
  const [head, data] = response.split("\r\n\r\n");
  assert.equal(Number(head.split(" ")[1]), status, response.slice(0, 360));
  assert.doesNotMatch(response, /private-test-key/);
  return data;
}

// Upstream deletes collections. Verify the child owns the loopback socket first.
export async function confirmListener(pid, port, attempts = 100) {
  const descriptor = "/proc/" + pid + "/fd";
  const address = "0100007F:" + port.toString(16).toUpperCase();
  for (let attempt = 0; attempt < attempts; attempt++) {
    const rows = (await readFile("/proc/net/tcp","utf8")).trim().split("\n");
    const listening = rows.map(row => row.trim().split(/\s+/))
      .filter(fields => fields[1] === address && fields[3] === "0A");
    if (listening.length === 1) {
      for (const fd of await readdir(descriptor)) {
        if (await readlink(descriptor + "/" + fd) === "socket:[" + listening[0][9] + "]") return;
      }
    }
    await delay(30);
  }
  throw new Error("Cannot verify ownership of the benchmark listener");
}
