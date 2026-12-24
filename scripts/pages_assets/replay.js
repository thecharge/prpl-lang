// Read the same numbered source lines and event rows that remain visible without JavaScript.
async function verified(article) {
  const lines = [...article.querySelectorAll("[data-line]")];
  const steps = [...article.querySelectorAll("[data-step]")];
  const events = steps.map(row => [Number(row.dataset.step), row.cells[1].textContent, row.cells[2].textContent]);
  if (!steps.length || lines.some((line, i) => Number(line.dataset.line) !== i + 1)) return false;
  if (steps.some(row => row.cells[0].textContent !== row.dataset.step || !lines[Number(row.dataset.step) - 1])) return false;
  const title = article.querySelector("h3").textContent;
  const identity = [...article.querySelectorAll("details dd")].map(node => node.textContent);
  const data = [article.dataset.case, title, lines.map(line => line.textContent), events, identity];
  const bytes = new TextEncoder().encode(JSON.stringify(data));
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return article.dataset.stamp === [...digest].map(n => n.toString(16).padStart(2, "0")).join("");
}

function display(section, article, step) {
  const rows = [...article.querySelectorAll("[data-step]")];
  const row = rows[step];
  const line = article.querySelector('[data-line="' + row.dataset.step + '"]');
  section.querySelectorAll("[aria-current]").forEach(node => node.removeAttribute("aria-current"));
  row.setAttribute("aria-current", "step");
  line.setAttribute("aria-current", "step");
  for (const [scroller, current] of [[article.querySelector("pre"), line], [article.querySelector(".replay-scroll"), row]]) {
    const box = scroller.getBoundingClientRect();
    const target = current.getBoundingClientRect();
    if (target.top < box.top || target.bottom > box.bottom) {
      scroller.scrollTop += target.top - box.top - Math.max(0, (box.height - target.height) / 2);
    }
  }
  section.querySelector("output").textContent =
    "Step " + (step + 1) + " of " + rows.length + " · Line " + row.dataset.step + "\n" +
    row.cells[1].textContent + " · " + row.cells[2].textContent;
  section.querySelector("[data-back]").disabled = step === 0;
  section.querySelector("[data-next]").disabled = step === rows.length - 1;
}

async function connect(section) {
  const cases = [...section.querySelectorAll("[data-case]")];
  const select = section.querySelector("select");
  try {
    if (!cases.length || select.options.length !== cases.length) throw Error();
    const valid = await Promise.all(cases.map(verified));
    if (valid.includes(false) || cases.some((item, i) => item.dataset.case !== select.options[i].value)) throw Error();
  } catch {
    cases.forEach(item => { item.hidden = true; });
    section.querySelector("[data-missing]").hidden = false;
    return;
  }
  let current;
  let step;
  function reset() {
    current = cases[select.selectedIndex];
    cases.forEach(item => { item.hidden = item !== current; });
    step = 0;
    display(section, current, step);
  }
  section.querySelector("[data-next]").addEventListener("click", () => display(section, current, ++step));
  section.querySelector("[data-back]").addEventListener("click", () => display(section, current, --step));
  select.addEventListener("change", reset);
  section.querySelector("output").hidden = false;
  section.querySelector(".lesson-actions").hidden = false;
  reset();
}
document.querySelectorAll("[data-replay]").forEach(connect);
