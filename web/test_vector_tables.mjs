import assert from "node:assert/strict";

export async function inspectTables(page, section, minimum = 10) {
  for (const width of [320, 390, 768, 1280]) {
    await page.setViewportSize({width, height: 844});
    const result = await section.evaluate(root => {
      const wrappers = [...root.querySelectorAll(".table-scroll")];
      const tables = wrappers.map(wrapper => {
        const cells = [...wrapper.querySelectorAll("th, td")];
        const broken = cells.filter(cell => getComputedStyle(cell).whiteSpace !== "nowrap");
        const wide = wrapper.scrollWidth > wrapper.clientWidth;
        wrapper.scrollLeft = wrapper.scrollWidth;
        const reachable = wrapper.scrollLeft + wrapper.clientWidth >= wrapper.scrollWidth - 1;
        wrapper.scrollLeft = 0;
        return {wide, reachable, broken: broken.length, keyboard: wrapper.tabIndex === 0};
      });
      return {tables, inside: root.scrollWidth <= root.clientWidth};
    });
    assert.ok(result.inside, "Panel overflow at " + width);
    assert.ok(result.tables.length >= minimum);
    assert.ok(result.tables.every(t => !t.broken && t.reachable && t.keyboard));
    if (width <= 390) assert.ok(result.tables.some(t => t.wide));
  }
  console.log("Labels stayed intact and table ends remained reachable at 320, 390, 768 and 1280 pixels.");
}
