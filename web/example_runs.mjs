import assert from "node:assert/strict";

export async function verifyExampleRuns(page) {
  const cases = [
    ["web_multi_session", "delta_bytes=0"],
    ["design_tokens_tui", "experience_tui_ok=true"],
    ["pulse", "pulse_ok=true"],
    ["prpl_task", "Run the demo build and test pipeline"],
    ["prpl_grep", "matched_lines=3"],
    ["prpl_jq", '"checkout"'],
    ["http_api_service", "hello"],
    ["shop", "Checkout items=2"],
    ["gateway", '{"route":"assets","file":"logo","upstream":"127.0.0.1:8082"}'],
    ["redis_lite", "INCR hits -> :42"],
    ["etl_1brc", "Port;-1;1;4;3;2"],
    ["station_analysis", "peak Port, East|4|16"],
    ["wasm_edge", "1,2,12"],
    ["vector_db", "exit 0"],
  ];
  const run = async expected => {
    await page.click('#toolbar button[data-cmd="run"]');
    await page.waitForFunction(() => !document.body.classList.contains("busy"));
    const output = await page.locator("#output").textContent();
    assert.match(output, /exit 0\]/, output);
    assert.ok(output.includes(expected), output);
  };
  for (const [project, expected] of cases) {
    await page.selectOption("#project", project);
    await run(expected);
  }
  await page.locator("#files li").filter({hasText: "server/requests.prpl"}).click();
  assert.equal(await page.inputValue("#args"), "--demo");
  await run('"id":2');
  await page.selectOption("#project", "examples");
  const lesson = name => page.locator("#files li").filter({hasText: name}).click();
  await lesson("14_distributed_stage_checkpoint.prpl");
  assert.equal(await page.inputValue("#level"), "3");
  await run("exit 0");
  await lesson("01_adults.prpl");
  assert.equal(await page.inputValue("#level"), "2");
  await run("Ada");
  await page.selectOption("#engine", "jit");
  await page.click('#toolbar button[data-cmd="run"]');
  await page.getByRole("button", {name: "Run with Tier-0 VM"}).click();
  await page.waitForFunction(() => document.querySelector("#output").textContent.includes("Ada"));
  assert.equal(await page.inputValue("#engine"), "vm");
  await page.selectOption("#project", "wasm_jit");
  await page.evaluate(() => window.__PRPL_IDE__.state.editor.setValue("fn main() { print(42) }"));
  await run("42");
  assert.match(await page.locator("#wat-view").textContent(), /export "main"/);
  console.log("Browser Run verified project inputs, per-file levels and JIT main.");
}
