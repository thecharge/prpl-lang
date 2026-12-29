import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { preview } from "./preview_server.mjs";

const cli = process.argv[2];
const {server, baseUrl, browser} = await preview();
const page = await browser.newPage({viewport: {width: 1366, height: 900}});
const errors = [];
page.on("pageerror", e => errors.push(e.message));
page.setDefaultTimeout(6000);
const focused = selector => page.locator(selector).evaluate(node => node === document.activeElement);
const click = selector => page.locator(selector).click();
const state = async () => JSON.parse(await page.textContent("#ds-semantics-out")).state;

async function verifyReplay(keys) {
  const args = ["run", "--vm", "examples/design_tokens_tui/main.prpl", "--", "--terminal", ...keys];
  const terminal = execFileSync(cli, args, {encoding: "utf8"}).replace(/\x1b\[[\d;]+m/g, "").trimEnd();
  assert.equal(await page.textContent("#ds-target-preview"), terminal);
}

async function climate() {
  await verifyReplay([]);
  const slider = page.getByRole("slider", {name: "Target temperature"});
  await slider.press("End");
  await slider.press("ArrowRight");
  assert.equal((await state()).temp_c, 30);
  await slider.press("Home");
  await slider.press("ArrowLeft");
  assert.equal((await state()).temp_c, 16);
  await slider.press("ArrowRight");
  await page.selectOption("#ds-source", "desktop");
  assert.match(await page.textContent("#ds-binding"), /target-c: 17;/);
  await page.locator("#ds-control").press("ArrowRight");
  assert.ok(await focused("#ds-settings"));
  assert.equal(await page.getAttribute("#ds-settings", "aria-selected"), "true");
  await page.getByRole("switch", {name: "Eco mode"}).press("Space");
  assert.ok(await page.isChecked("#ds-eco"));
  assert.match(await page.textContent("#ds-status"), /Eco on/);
  await page.locator('[value="auto"]').press("ArrowRight");
  assert.equal((await state()).mode, "heat");
  for (const invalid of ["", "15", "21.5", "31"]) {
    await page.fill("#ds-number", invalid);
    await click("#ds-save");
    assert.ok(await focused("#ds-number"));
    assert.equal(await page.getAttribute("#ds-number","aria-invalid"), "true");
    assert.match(await page.getByRole("spinbutton").getAttribute("aria-describedby"), /ds-error/);
    assert.equal((await state()).temp_c, 17);
  }
  await page.fill("#ds-number", "22");
  await page.locator("#ds-number").press("Enter");
  assert.equal(await page.textContent("#ds-error"), "");
  const keys = ["+", "settings", "eco", "heat"];
  await verifyReplay(keys);
  await page.locator("#ds-reset").press("Enter");
  assert.ok(await page.getByRole("alertdialog", {name: "Reset thermostat?"}).isVisible());
  assert.ok(await focused('[data-key="cancel"]'));
  await verifyReplay([...keys, "reset"]);
  await page.keyboard.press("Escape");
  assert.ok(await focused("#ds-reset"));
  assert.match(await page.textContent("#ds-status"), /cancelled/);
  await verifyReplay([...keys, "reset", "cancel"]);
  await page.keyboard.press("Space");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  assert.ok(await focused("#ds-reset"));
  assert.deepEqual(await state(), {temp_c: 21, eco: false, mode: "auto", screen: "control", notice:"reset"});
  await verifyReplay([...keys, "reset", "confirm"]);
  assert.match(await page.textContent("#ds-contrast-out"), /CPU .*No GPU readback/);
  for (const [value, pattern] of [["swift", /Color/], ["compose", /0xFF[0-9a-f]{6}/],
    ["lvgl", /uint16_t/], ["micro", /TEMP 21C/], ["web", /@layer tokens/]]) {
    await page.selectOption("#ds-source", value);
    assert.match(await page.textContent("#ds-binding"), pattern);
    if (value === "lvgl") {
      const readTable = async () => (await page.textContent("#ds-binding")).match(/\{([0-9,]+)\}/)[1].split(",").map(Number);
      const before = await readTable();
      await click('[data-val="expressive"]');
      const after = await readTable();
      assert.notDeepEqual(before, after);
      assert.ok((await page.textContent("#ds-spring-lut")).includes(after.join(", ")));
    }
    await verifyReplay([]);
  }
}

async function controls() {
  const tip = page.getByRole("tooltip");
  await page.locator('[data-action="contrast"]').focus();
  assert.ok(await tip.isVisible());
  await page.keyboard.press("Escape");
  assert.ok(!await tip.isVisible());
  await page.locator("main details summary").first().press("Enter");
  assert.ok(await page.isVisible("#ds-semantics-out"));
  await page.locator("#ds-jump").press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  assert.ok(await focused('a[role="menuitem"][href="#color-wcag-rgb565"]'));
  await page.keyboard.press("Escape");
  assert.ok(await focused("#ds-jump"));
  await page.locator("#ds-source").press("Alt+ArrowDown");
  await page.keyboard.press("Escape");
  assert.ok(await focused("#ds-source"));
  await page.locator('[name="role"][value="ok"]').press("Space");
  assert.ok(await page.locator("#ds-all").evaluate(el => el.indeterminate));
  assert.equal(await page.locator("#ds-colors th[scope=row]").count(), 3);
  assert.equal(await page.locator(".ds-scroll th[scope=col]").count(), 3);
  await click("#ds-all");
  assert.equal(await page.locator("#ds-colors tr").count(), 4);
  await page.emulateMedia({reducedMotion: "reduce"});
  await page.waitForFunction(() => document.querySelector("#ds-motion").value === "reduced");
  await page.selectOption("#ds-motion", "none");
  await click('[data-action="play-spring"]');
  assert.match(await page.textContent("#ds-spring-stats"), /none · 0 ms/);
  assert.equal(await page.locator("#ds-spring-puck").evaluate(e => e.style.opacity), "1");
  await page.emulateMedia({forcedColors:"active"});
  assert.equal(await page.locator("#ds-web").evaluate(e => getComputedStyle(e).borderTopWidth), "2px");
  await page.emulateMedia({forcedColors:"none", reducedMotion:"no-preference"});
}

async function themes() {
  for (const theme of ["dark", "light"]) {
    if (theme === "light") await click('[data-action="theme"]');
    for (const contrast of ["standard", "more"]) {
      if (contrast === "more") await click('[data-action="contrast"]');
      const args = ["--json", theme, contrast, "none", "en"];
      const {tokens} = JSON.parse(execFileSync(cli, ["run", "--vm", "examples/design_tokens_tui/main.prpl", "--", ...args]));
      const css = await page.evaluate(() => {
        const style = id => getComputedStyle(document.getElementById(id));
        return [style("ds-web").backgroundColor, style("ds-web").color, style("ds-reading").color,
          style("ds-status").color, style("ds-web").gap, style("ds-reading").fontSize, style("ds-control").transitionDuration];
      });
      const rgb = role => "rgb(" + [...Buffer.from(tokens[role].hex.slice(1), "hex")].join(", ") + ")";
      assert.deepEqual(css, [...["surface","text","accent","ok"].map(rgb), tokens.space.medium*16 + "px",
        tokens.size.reading*16 + "px", "0s"]);
    }
    await click('[data-action="contrast"]');
  }
  await click('[data-action="locale"]');
  await click("#ds-settings");
  for (const width of [320,390,1440]) {
    await page.setViewportSize({width,height:800});
    assert.ok(await page.evaluate(() => document.body.scrollWidth <= innerWidth &&
      [...document.querySelectorAll("#ds-web label, #ds-web button, #ds-web")].every(e => e.scrollWidth <= e.clientWidth+1)));
    assert.match(await page.textContent("#ds-number-name"), /желаната температура/);
    await page.locator("#ds-number").focus();
    await page.keyboard.press("Tab");
    assert.ok(await focused("#ds-save"));
    await page.waitForFunction(() => {
      const box = document.querySelector("#ds-save").getBoundingClientRect();
      return box.bottom <= innerHeight && box.top >= 0 &&
        document.elementFromPoint(box.x + 5, box.y + 5)?.id === "ds-save";
    });
  }
  assert.ok(await page.getByRole("link", {name:"Follow the code"}).getAttribute("href") === "guides/design-system-and-tui.html");
}

async function replay() {
  const session = await page.context().newCDPSession(page);
  async function memory() {
    await session.send("HeapProfiler.collectGarbage");
    return (await session.send("Runtime.getHeapUsage")).usedSize;
  }
  const before = await memory();
  const times = await page.evaluate(async () => {
    const button = document.querySelector('[data-action="theme"]');
    const samples = [];
    for (let i=0; i<40; i++) {
      const t = performance.now();
      button.click();
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      samples.push(performance.now()-t);
    }
    return samples.sort((a,b) => a-b);
  });
  const after = await memory();
  console.log({toggles: times.length, p50Ms:times[19], p95Ms: times[37], jsBeforeBytes:before, jsAfterBytes:after});
}

async function adoption() {
  await page.getByRole("link", {name: "Follow the code"}).click();
  await page.locator('main a[href="../benchmarks.html?suite=design_tokens_tui"]').click();
  const receipt = JSON.parse(await readFile("benchmarks/design_tokens_receipt.json"));
  const tab = page.locator(".ds-control[data-suite=design_tokens_tui]");
  await page.waitForFunction(() => document.querySelector(".ds-control[data-suite=design_tokens_tui]")?.getAttribute("aria-selected") === "true");
  await tab.press("ArrowLeft");
  await page.keyboard.press("ArrowRight");
  await page.waitForFunction(() => document.querySelector(".ds-control[data-suite=design_tokens_tui]")?.getAttribute("aria-selected") === "true");
  assert.equal(await tab.getAttribute("aria-selected"), "true");
  assert.equal(await page.textContent("#story-win-value"), receipt.prpl.avg_render_emit_ms + " ms");
  assert.ok((await page.textContent("#story-win-sub")).includes(receipt.z3_obligations_proved + " proof obligations"));
  await page.goto(baseUrl + "/ide/index.html#project=greeting");
  await page.waitForFunction(() => window.monaco?.editor.getEditors().some(e => e.getValue().includes("print(greet(")));
  await page.evaluate(() => window.monaco.editor.getEditors().find(e => e.getValue().includes("print(greet(")).focus());
  await click('.ds-control[data-cmd="run"]');
  await page.locator("#output").filter({hasText:"Hello, PRPL!"}).waitFor();
  assert.ok(await page.evaluate(() => window.monaco.editor.getEditors().some(e => e.hasTextFocus())));
}

try {
  let observedProgress = false;
  await page.route("**/prpl_wasm_web_bg.wasm", async route => {
    observedProgress = await page.isVisible("#ds-loading");
    assert.equal(await page.locator("#ds-loading").getAttribute("value"), null);
    await route.continue();
  });
  await page.addInitScript(() => {
    const watch = new MutationObserver(() => {
      if (document.querySelector('#prpl-design-lab[aria-busy="false"]')) {
        watch.disconnect();
        requestAnimationFrame(() => requestAnimationFrame(() => performance.mark("climate-frame")));
      }
    });
    watch.observe(document, {subtree:true, attributes:true, attributeFilter:["aria-busy"]});
  });
  await page.goto(baseUrl + "/design-system.html");
  await page.waitForFunction(() => performance.getEntriesByName("climate-frame").length);
  console.log("First frame ms", await page.evaluate(() => performance.getEntriesByName("climate-frame")[0].startTime));
  await page.unroute("**/prpl_wasm_web_bg.wasm");
  assert.ok(observedProgress);
  assert.ok(!await page.isVisible("#ds-loading"));
  await climate();
  await controls();
  await themes();
  await replay();
  await adoption();
  assert.deepEqual(errors, []);
  console.log("Terminal replay, keyboard, themes, source bindings, IDE and receipt checks passed");
} finally {
  await browser.close();
  server.close();
}
