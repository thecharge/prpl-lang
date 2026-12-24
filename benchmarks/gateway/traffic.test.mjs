import assert from "node:assert/strict";
import {test} from "node:test";
import {latency, reconcile} from "./traffic.mjs";

const path = "/items/23";
const upstream = "backup";
const issued = [{path}];
const arrivals = [{path, label: "primary"}, {path, label: upstream}];
const replies = [{path, status: 200, upstream, body: JSON.stringify({upstream, path})}];
const gateway = [{path, upstream, id: "23", attempts: 2}];

test("one fallback with two arrivals produces exactly one response", () => {
  assert.deepEqual(reconcile(issued, replies, gateway, arrivals),
    {retries: 1, repeatedArrivals: 1, missing: 0});
  assert.throws(() => reconcile(issued, [], gateway, arrivals), /missing client replies/);
  assert.throws(() => reconcile(issued, replies.concat(replies), gateway, arrivals), /duplicate reply/);
  assert.throws(() => reconcile(issued, replies, [], arrivals), /missing gateway/);
  assert.throws(() => reconcile(issued, replies, gateway, arrivals.slice(0, 1)), /no matching/);
  assert.throws(() => reconcile(issued, replies, gateway, arrivals.concat(arrivals)), /unbounded/);
  assert.throws(() => reconcile(issued, [{...replies[0], body: "{}"}], gateway, arrivals));
});

test("latency includes failed requests", () => {
  const rows = Array.from({length: 100}, (_, i) => ({start: 1, end: i + 2, status: i ? 200 : 503}));
  assert.deepEqual(latency(rows.reverse()), {count: 100, failures: 1, p50: 50, p95: 95, p99: 99, worst: 100});
});
