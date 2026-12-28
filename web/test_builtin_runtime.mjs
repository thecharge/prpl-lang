import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { sources } from "./builtin_cases.mjs";
import { preview } from "./preview_server.mjs";

const PROVE_BOUNDED = readFileSync(
  new URL("../assets/prpl/web/prove_bounded.prpl", import.meta.url),
  "utf8",
).trimEnd();

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  for (const [assumption, assertion, status] of [
    ["false", "true", "INCONCLUSIVE"], ["true", "false", "FAILED"], ["true", "true", "BOUNDED_PASS"]
  ]) {
    const trial = await page.evaluate(async source => {
      const bridge = await import("./wasm-bridge.js");
      await bridge.initPrplWasm();
      return bridge.runPrplTool("prove", source, {level:3});
    }, PROVE_BOUNDED.replace("ASSUMPTION", assumption).replace("ASSERTION", assertion));
    assert.ok(trial.output.startsWith(status), trial.output);
    assert.equal(trial.exit_code, Number(status !== "BOUNDED_PASS"));
  }
  const predicates = await page.evaluate(async () => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return [
      "filter([1], x => x + 1)",
      "[1] |> filter(x => x + 1)",
      "filter([1], x => { return })",
      "filter([1], x => { if x > 0 { return true } })",
      "filter(`ab`, x => x)",
      "fn size(): int { let xs = filter([1], x => { return x > 0 })\nreturn len(xs) }\nprint(size())"
    ]
      .map(source => bridge.runPrplVm(source, {level:3}));
  });
  for (const result of predicates.slice(0, -1)) {
    assert.equal(result.exit_code, 3);
    assert.match(result.stderr, /E005/);
  }
  assert.equal(predicates.at(-1).exit_code, 0);
  assert.equal(predicates.at(-1).stdout, "1\n");
  const results = await page.evaluate(async cases => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return cases.map(({source, options, proof, invalid}) => [
      proof ? bridge.runPrplTool("prove", invalid, options) : bridge.runPrplVm(invalid, options),
      ...(proof
      ? [bridge.runPrplTool("prove", source, options)]
      : [false, true].map(treeShake => bridge.runPrplVm(source, {...options, treeShake})))
    ]);
  }, sources);
  for (const [index, {name, written, expected, proof}] of sources.entries()) {
    const [rejected, ...runs] = results[index];
    assert.equal(rejected.exit_code, 3, name + " " + JSON.stringify(rejected));
    assert.match(proof ? rejected.output : rejected.stderr, /E005/, name);
    for (const result of runs) {
      assert.equal(result.exit_code, 0, name + " " + JSON.stringify(result));
      if (proof) {
        assert.equal(result.proved, 0, name);
        assert.equal(result.sampled_pass, 1, name);
        assert.equal(result.proof_kind, "bounded_sampling", name);
        assert.equal(result.failed, 0, name);
      } else {
        assert.equal(result.stdout, expected, name);
        assert.equal(result.stderr, "", name);
        assert.ok(result.otel_spans.some(span => span.name === "program"), name);
        assert.deepEqual(result.written_files, written, name);
      }
    }
  }
  console.log(sources.length + " builtin programs passed in Chromium. Browser proof checks use bounded trials.");
} finally {
  await browser.close();
  server.close();
}
