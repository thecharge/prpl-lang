import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { preview } from "./preview_server.mjs";

const project = new URL("../examples/household_power/", import.meta.url);
const source = fileURLToPath(new URL("main.prpl", project));
const compiler = resolve(process.argv[2]);
const archive = process.argv[3] && resolve(process.argv[3]);
const cwd = mkdtempSync(join(tmpdir(), "prpl-meter-"));
try {
  await verify();
} finally {
  rmSync(cwd, { recursive: true, force: true });
}

async function verify() {
  const binary = join(cwd, "meter");
  const header = "Date;Time;Global_active_power;Global_reactive_power;Voltage;Global_intensity;Sub_metering_1;Sub_metering_2;Sub_metering_3";
  const records = [header, "1/1/2024;00:00:00;1.200;0.000;230.000;4.000;1.000;2.000;3.000",
    "1/1/2024;00:01:00;?;?;?;?;?;?;", "2/1/2024;00:00:00;3.000;0.500;245.000;7.000;0.000;0.000;0.000"];
  writeFileSync(join(cwd, "input.txt"), records.join("\r\n"));
  execFileSync(compiler, ["build", "--level", "3", source, "-o", binary], { cwd });
  const text = execFileSync(binary, ["input.txt", "1024", "all"], { cwd, encoding: "utf8" });
  const { browser, server } = await preview();
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.goto(new URL("index.html", project).href);
    const input = page.locator("#file");
    const upload = content => input.setInputFiles({name: "test.meter", mimeType: "text/plain", buffer: Buffer.from(content)});
    const first = () => page.locator("tbody tr").first().locator("td").allTextContents();
    for (const bad of [text.slice(0, 60), text.replace("1200", "1201"), text.replace("gap 20240101 2 1", "gap 20240101 2 0")]) {
      await upload(bad);
      await page.getByText(/inconsistent report/).waitFor();
      assert.equal(await page.locator("main").isVisible(), true);
      assert.equal(await page.locator("#report").isVisible(), false);
    }
    await upload(text);
    await page.locator("#report").waitFor();
    assert.deepEqual(await first(), ["00:00", "1", "1200", "60", "120", "180", "840"]);
    const heat = page.locator("#heat");
    const pixel = (x, y) => heat.evaluate((c, [x, y]) => Array.from(c.getContext("2d").getImageData(x, y, 1, 1).data), [x, y]);
    assert.deepEqual(await pixel(1, 0), [234, 123, 172, 255]);
    assert.deepEqual(await pixel(2, 0), [8, 16, 24, 255]);
    await page.selectOption("#span", "5");
    assert.match(await page.textContent("#detail"), /1 of 5 minutes measured · 20.00 Wh/);
    await heat.press("ArrowRight");
    assert.deepEqual(await first(), ["00:01", "2", "Missing reading"]);
    await heat.press("ArrowLeft");
    await heat.press("ArrowDown");
    assert.equal((await first())[2], "3000");
    for (const width of [320, 390, 1440]) {
      await page.setViewportSize({width, height: 850});
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      const box = await heat.boundingBox();
      await heat.click({position: {x: box.width / 2, y: box.height / 4}});
      assert.deepEqual(await first(), ["12:00", "—", "No row"]);
    }
    if (archive) {
      await input.setInputFiles(archive);
      await page.getByText(/2,075,259 readings/).waitFor({timeout: 90000});
      assert.deepEqual(await first(), ["17:24", "1", "4216", "0", "60", "1020", "3136"]);
      await page.selectOption("#day", {label: "2006-12-21"});
      await page.fill("#minute", "11:23");
      assert.deepEqual(await first(), ["11:23", "6840", "Missing reading"]);
      assert.deepEqual(await pixel(683, 5), [234, 123, 172, 255]);
      if (await page.locator("#signals").isVisible()) {
        assert.match(await page.textContent("#peaks"), /2, 1, 4, 3, 5 cycles/);
        assert.match(await page.textContent("#windows"), /15 minutes/);
        assert.match(await page.textContent("#detection"), /300 W missed.*600 W detected after 4 min.*1200 W detected after 2 min.*2400 W detected after 1 min/);
        const readLoss = async () => Number((await page.textContent("#loss")).split(" ")[2]);
        assert.ok(Math.abs((await readLoss()) - 9080043.06223642) < 0.001);
        await page.selectOption("#keep", "0");
        assert.ok(Math.abs((await readLoss()) - 281851948.7984636) < 0.05);
        await page.selectOption("#keep", "720");
        assert.ok((await readLoss()) < 1e-12);
        await page.selectOption("#keep", "5");
      } else if (process.argv[4] === "--signals") assert.fail("PRPL signal analysis missing");
      const root = fileURLToPath(new URL("../target/delivery/", import.meta.url));
      mkdirSync(root, {recursive: true});
      const report = join(mkdtempSync(join(root, "household-")), "report.png");
      await page.screenshot({path: report, fullPage: true});
      console.log("Household screenshot", report);
    }
    assert.deepEqual(errors, []);
    console.log("Verified PRPL heatmap, interval totals, missing data, navigation and corrupt input recovery.");
  } finally {
    await browser.close();
    server.close();
  }
}
