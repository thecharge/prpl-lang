import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const cases = [
  ["vector_db", "Cosine rows=", "Cosine", "Dot", "Dot rows="],
  ["gateway", '"upstream":"127.0.0.1:8081"', ":8081", ":9081", '"upstream":"127.0.0.1:9081"'],
  ["redis_lite", "INCR hits -> :42", "SET hits 40", "SET hits 50", "INCR hits -> :52"],
  ["etl_1brc", "warning Port, East", "warning ", "alert ", "alert Port, East"],
  ["station_analysis", "row Hill|422|4|36|115|3", "i - 2", "i - 1", "row Hill|422|4|36|75|2"],
  ["wasm_edge", "1,2,12", "sum(values)", "max(values)", "1,2,15"],
];

const {server, baseUrl, browser} = await preview();
try {
  for (const [id, original, before, after, changed] of cases) {
    const page = await browser.newPage();
    await page.goto(baseUrl + "/ide/index.html#project=" + id);
    const output = page.locator("#output");
    await page.waitForFunction(() => document.querySelector("#output").textContent.includes("exit "));
    assert.equal(await page.inputValue("#project"), id);
    assert.ok((await output.textContent()).includes(original), await output.textContent());
    if (id === "station_analysis") {
      for (const [mode, expected] of [
        ["Port, East", "<title id=\"heading\">Port, East temperature and residuals</title>"],
        ["--parquet", "Parquet export needs the native station_archive helper"],
        ["--rows", '"record_id":7'],
        ["", "peak Port, East|4|16"],
      ]) {
        await page.click("#more-tools summary");
        await page.fill("#args", ("stations.csv temperatures.csv " + mode).trim());
        await page.click("#more-tools summary");
        await page.click('#toolbar button[data-cmd="run"]');
        await page.waitForFunction(() => !document.body.classList.contains("busy"));
        const actual = await output.textContent();
        assert.ok(actual.includes(expected), actual);
        assert.match(actual, mode === "--parquet" ? /exit [1-9]/ : /exit 0\]/);
      }
    }
    await page.evaluate(([from, to]) => {
      const editor = window.__PRPL_IDE__.state.editor;
      const source = editor.getValue();
      if (!source.includes(from)) throw new Error("Missing editable input: " + from);
      editor.setValue(source.replace(from, to));
    }, [before, after]);
    await page.click('#toolbar button[data-cmd="run"]');
    await page.waitForFunction(() => !document.body.classList.contains("busy"));
    const result = await output.textContent();
    assert.match(result, /exit 0\]/, result);
    assert.ok(result.includes(changed) && !result.includes(original), result);
    console.log(id, "loaded, edited and ran", changed);
    await page.close();
  }
} finally {
  await browser.close();
  server.close();
}
