import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const {browser, server, baseUrl} = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const results = await page.evaluate(async () => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    const lessons = await (await fetch("../docs/kb.json")).json();
    const projects = await (await fetch("./projects.json")).json();
    const data = projects.find(p => p.id === "examples").files;
    const files = {"data/people.csv":data["data/people.csv"], "data/events.jsonl":data["data/events.jsonl"]};
    const rows = [];
    for (const lesson of lessons.filter(e => e.id.startsWith("language/"))) {
      // The Run entry point executes main, while Test executes the original block in book_journeys.
      // Keep every helper, assertion, fixture and operation in the lesson body.
      const entry = lesson.code.includes("let mut ")
        ? "@allow_mutation(`preserve the lesson test body in main`)\nfn main() {" : "fn main() {";
      const source = lesson.code.replace(/^(?:@e2e\s+)?test `[^`]*` \{/m, entry);
      if (source === lesson.code || /^test /m.test(source)) throw Error(lesson.id);
      const opts = {level: /@(gpu|stage)\b/.test(lesson.code) ? 3 : 2, files};
      const vm = bridge.runPrplVm(source, opts);
      const jit = await bridge.runPrplWasmJit(source, opts);
      rows.push({id:lesson.id, expected:lesson.output, vm, jit});
    }
    return rows;
  });
  const executed = new Set();
  for (const {id,expected,vm,jit} of results) {
    assert.equal(vm.exit_code, 0, id + " " + vm.stderr);
    assert.equal(vm.stdout, expected, id);
    if (jit.exit_code === 0) {
      assert.ok(jit.wasmSize > 0);
      assert.equal(jit.stdout, expected, id);
      executed.add(id);
      console.log(id, "VM and JIT", jit.wasmSize, "WASM bytes");
    } else {
      assert.equal(jit.exit_code, 3, id + " " + jit.stderr);
      assert.equal(jit.wasmSize, 0);
      assert.equal(jit.stdout, "");
      assert.match(jit.stderr, /^wasm-lite: .*unsupported/);
      console.log(id, "VM only", jit.stderr.split("\n")[0].slice(0, 100));
    }
  }
  assert.equal(results.length, 20);
  assert.ok(executed.has("language/01-hello-and-install"));
  assert.ok(executed.has("language/11-proofs-and-targets"));
} finally {
  await browser.close();
  server.close();
}
