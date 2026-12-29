import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const people = readFileSync(new URL("../docs/data/people.csv", import.meta.url), "utf8");
const events = readFileSync(new URL("../docs/data/events.jsonl", import.meta.url), "utf8");

async function expectLesson(page, lesson) {
  const output = page.locator("#output");
  await output.getByText(`PASS ${lesson.title}`, { exact: false }).waitFor();
  const text = await output.innerText();
  assert.ok(text.includes("1 passed, 0 failed"), lesson.id);
  assert.ok(lesson.output.trim().length > 0, lesson.id);
  assert.ok(text.includes(lesson.output.trimEnd()), `${lesson.id}: ${text}`);
  const project = await page.evaluate(() => {
    const { currentProject, files } = window.__PRPL_IDE__.state;
    return { id: currentProject.id, source: files["scratch.prpl"], people: files["data/people.csv"], events: files["data/events.jsonl"] };
  });
  assert.equal(project.id, "examples", lesson.id);
  assert.equal(project.people, people, lesson.id);
  assert.equal(project.events, events, lesson.id);
  assert.equal(project.source.trimEnd(), lesson.code.trimEnd(), lesson.id);
}

export async function verifyBookJourneys(browser, baseUrl) {
  const context = await browser.newContext();
  let lessons;
  try {
    const kb = await context.request.get(`${baseUrl}/docs/kb.json`);
    assert.ok(kb.ok());
    lessons = (await kb.json()).filter((lesson) => lesson.id.startsWith("language/"));
    assert.ok(lessons.length > 0);
  } finally {
    await context.close();
  }
  for (const lesson of lessons) {
    const page = await browser.newPage();
    try {
      await page.goto(`${baseUrl}/${lesson.id}.html`);
      await page.getByRole("link", { name: "Try in Browser IDE" }).first().click();
      await expectLesson(page, lesson);
      await page.goto(`${baseUrl}/ide/index.html`);
      const code = page.locator("pre").filter({ has: page.locator("code.language-prpl") })
        .filter({ hasText: lesson.title });
      await code.getByRole("button").click();
      await expectLesson(page, lesson);
    } finally {
      await page.close();
    }
  }
  return lessons.length;
}
