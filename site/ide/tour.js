// Interactive 16-Chapter "Tour of PRPL" split-pane module (Task 10.5).
// Uses strict-CSP ES modules, #code= deep links, and live Browser WASM assertion grading.
import { encodeShareSnippet } from "./share.js";
import { runInWorker } from "./wasm-bridge.js";

export const TOUR_CHAPTERS = [
  {
    id: "01",
    title: "01. Hello, Values & Functions",
    bookHref: "../language/01-hello-and-install.html",
    level: 1,
    summary: "Declare typed functions with `fn`, immutable bindings with `let`, and interpolated backtick strings.",
    exercise: "Implement `greet(name: text): text` to return `Hello, {name}!`.",
    starter: "fn greet(name: text): text {\n    return `TODO`\n}\n\nfn main() {\n    print(greet(`PRPL`))\n}\n",
    solution: "fn greet(name: text): text {\n    return `Hello, {name}!`\n}\n\nfn main() {\n    print(greet(`PRPL`))\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(greet(`PRPL`) == `Hello, PRPL!`, `greet must return Hello, PRPL!`)\n    assert(greet(`Ada`) == `Hello, Ada!`, `greet must interpolate name`)\n    print(`TOUR_PASS_01`)\n}\n",
    expect: "TOUR_PASS_01",
  },
  {
    id: "02",
    title: "02. Types, Strings & Slices",
    bookHref: "../language/02-bindings-and-math.html",
    level: 1,
    summary: "PRPL uses explicit numeric types, checked arithmetic, and backtick strings.",
    exercise: "Implement `clamp_pct(v: int): int` clamping values into `0..100`.",
    starter: "fn clamp_pct(v: int): int {\n    return v\n}\n\nfn main() {\n    print(`{clamp_pct(120)}`)\n}\n",
    solution: "fn clamp_pct(v: int): int {\n    if v < 0 { return 0 }\n    if v > 100 { return 100 }\n    return v\n}\n\nfn main() {\n    print(`{clamp_pct(120)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(clamp_pct(-5) == 0, `low clamp`)\n    assert(clamp_pct(42) == 42, `mid pass`)\n    assert(clamp_pct(120) == 100, `high clamp`)\n    print(`TOUR_PASS_02`)\n}\n",
    expect: "TOUR_PASS_02",
  },
  {
    id: "03",
    title: "03. Records, Enums & Narrowing",
    bookHref: "../language/03-strings-and-text.html",
    level: 1,
    summary: "Model domain states with `enum` and narrow variants safely using `if x is Variant`.",
    exercise: "Implement `is_ready(s: State): bool` returning `true` only for `State.Ready`.",
    starter: "enum State {\n    Boot\n    Ready\n    Stopped\n}\n\nfn is_ready(s: State): bool {\n    return false\n}\n\nfn main() {\n    print(`{is_ready(State.Ready)}`)\n}\n",
    solution: "enum State {\n    Boot\n    Ready\n    Stopped\n}\n\nfn is_ready(s: State): bool {\n    return s is State.Ready\n}\n\nfn main() {\n    print(`{is_ready(State.Ready)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(is_ready(State.Ready), `Ready must be true`)\n    assert(!is_ready(State.Boot), `Boot must be false`)\n    assert(!is_ready(State.Stopped), `Stopped must be false`)\n    print(`TOUR_PASS_03`)\n}\n",
    expect: "TOUR_PASS_03",
  },
  {
    id: "04",
    title: "04. Typed Errors & Validation",
    bookHref: "../language/04-slices-and-destructuring.html",
    level: 2,
    summary: "Return `T or E` for recoverable failures and handle them explicitly with `or`.",
    exercise: "Implement `safe_div(a: int, b: int): int or text` returning `err` when `b == 0`.",
    starter: "fn safe_div(a: int, b: int): int or text {\n    return div(a, b)\n}\n\nfn main() {\n    let v = safe_div(10, 2) or 0\n    print(`{v}`)\n}\n",
    solution: "fn safe_div(a: int, b: int): int or text {\n    if b == 0 { return err `division by zero` }\n    return div(a, b)\n}\n\nfn main() {\n    let v = safe_div(10, 2) or 0\n    print(`{v}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    let ok = safe_div(20, 4) or -1\n    let bad = safe_div(20, 0) or -1\n    assert(ok == 5 && bad == -1, `safe_div must guard zero`)\n    print(`TOUR_PASS_04`)\n}\n",
    expect: "TOUR_PASS_04",
  },
  {
    id: "05",
    title: "05. Collections & Pipelines",
    bookHref: "../language/05-schemas-and-validation.html",
    level: 2,
    summary: "Transform lists cleanly with `filter`, `map`, and `sum` without hidden side effects.",
    exercise: "Implement `sum_positive(xs: int[]): int` summing only positive entries.",
    starter: "fn sum_positive(xs: int[]): int {\n    return 0\n}\n\nfn main() {\n    print(`{sum_positive([-2, 3, 5])}`)\n}\n",
    solution: "fn sum_positive(xs: int[]): int {\n    let mut total = 0\n    for x in xs {\n        if x > 0 { total = total + x }\n    }\n    return total\n}\n\nfn main() {\n    print(`{sum_positive([-2, 3, 5])}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(sum_positive([-2, 3, 5, -1, 4]) == 12, `sum_positive must sum positives`)\n    assert(sum_positive([-1, -2]) == 0, `empty positive sum is 0`)\n    print(`TOUR_PASS_05`)\n}\n",
    expect: "TOUR_PASS_05",
  },
  {
    id: "06",
    title: "06. Modules & Capabilities",
    bookHref: "../language/06-errors-enums-and-is.html",
    level: 2,
    summary: "Packages declare explicit capability ceilings in `pkg.toml` and export public APIs with `export fn`.",
    exercise: "Implement `export fn api_version(): int` returning `2`.",
    starter: "export fn api_version(): int {\n    return 1\n}\n\nfn main() {\n    print(`v{api_version()}`)\n}\n",
    solution: "export fn api_version(): int {\n    return 2\n}\n\nfn main() {\n    print(`v{api_version()}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(api_version() == 2, `api_version must return 2`)\n    print(`TOUR_PASS_06`)\n}\n",
    expect: "TOUR_PASS_06",
  },
  {
    id: "07",
    title: "07. Tests & Deterministic Defer",
    bookHref: "../language/07-memory-ring-and-board.html",
    level: 2,
    summary: "Write built-in `test` blocks and guarantee LIFO cleanup with `defer`.",
    exercise: "Implement `square(n: int): int` returning `n * n`.",
    starter: "fn square(n: int): int {\n    return n\n}\n\nfn main() {\n    print(`{square(6)}`)\n}\n",
    solution: "fn square(n: int): int {\n    return n * n\n}\n\nfn main() {\n    print(`{square(6)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(square(6) == 36 && square(-4) == 16, `square must return n * n`)\n    print(`TOUR_PASS_07`)\n}\n",
    expect: "TOUR_PASS_07",
  },
  {
    id: "08",
    title: "08. Bounded Memory Arenas",
    bookHref: "../language/08-cap-concurrency.html",
    level: 2,
    summary: "Enforce hard RAM ceilings with `mem.limit(N<MB>)` and zero GC pauses.",
    exercise: "Implement `fits_budget(used: int, req: int, cap: int): bool` without overflow.",
    starter: "fn fits_budget(used: int, req: int, cap: int): bool {\n    return false\n}\n\nfn main() {\n    print(`{fits_budget(4, 2, 10)}`)\n}\n",
    solution: "fn fits_budget(used: int, req: int, cap: int): bool {\n    if used < 0 || req < 0 || cap < 0 || used > cap { return false }\n    return req <= cap - used\n}\n\nfn main() {\n    print(`{fits_budget(4, 2, 10)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(fits_budget(4, 6, 10), `exact fit allowed`)\n    assert(!fits_budget(4, 7, 10), `over budget rejected`)\n    print(`TOUR_PASS_08`)\n}\n",
    expect: "TOUR_PASS_08",
  },
  {
    id: "09",
    title: "09. Lazy Streams & Pipelines",
    bookHref: "../language/09-streams-and-pipelines.html",
    level: 2,
    summary: "Process large logs inside bounded RAM using lazy pipelines and streaming filters.",
    exercise: "Implement `count_above(xs: int[], threshold: int): int`.",
    starter: "fn count_above(xs: int[], threshold: int): int {\n    return 0\n}\n\nfn main() {\n    print(`{count_above([10, 25, 30], 20)}`)\n}\n",
    solution: "fn count_above(xs: int[], threshold: int): int {\n    let mut n = 0\n    for x in xs {\n        if x > threshold { n = n + 1 }\n    }\n    return n\n}\n\nfn main() {\n    print(`{count_above([10, 25, 30], 20)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(count_above([10, 25, 30, 5], 20) == 2, `two elements above 20`)\n    print(`TOUR_PASS_09`)\n}\n",
    expect: "TOUR_PASS_09",
  },
  {
    id: "10",
    title: "10. Structured Concurrency",
    bookHref: "../language/10-physical-units.html",
    level: 2,
    summary: "Run bounded deterministic fan-out with `for x in xs cap N` and MVCC `Board<T>`.",
    exercise: "Implement `double_all(xs: int[]): int[]` doubling each element.",
    starter: "fn double_all(xs: int[]): int[] {\n    return xs\n}\n\nfn main() {\n    print(`{double_all([1, 2, 3])}`)\n}\n",
    solution: "fn double_all(xs: int[]): int[] {\n    return for x in xs cap 4 { yield x * 2 }\n}\n\nfn main() {\n    print(`{double_all([1, 2, 3])}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(double_all([1, 2, 3]) == [2, 4, 6], `double_all must double each item`)\n    print(`TOUR_PASS_10`)\n}\n",
    expect: "TOUR_PASS_10",
  },
  {
    id: "11",
    title: "11. Formal Proofs & Units",
    bookHref: "../language/11-proofs-and-targets.html",
    level: 3,
    summary: "Verify numeric invariants at compile time with Z3 `prove` blocks and SI physical units.",
    exercise: "Implement `abs_int(x: int): int` returning a non-negative magnitude.",
    starter: "fn abs_int(x: int): int {\n    return x\n}\n\nfn main() {\n    print(`{abs_int(-9)}`)\n}\n",
    solution: "fn abs_int(x: int): int {\n    if x < 0 { return -x }\n    return x\n}\n\nfn main() {\n    print(`{abs_int(-9)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(abs_int(-9) == 9 && abs_int(4) == 4 && abs_int(0) == 0, `abs_int must be non-negative`)\n    print(`TOUR_PASS_11`)\n}\n",
    expect: "TOUR_PASS_11",
  },
  {
    id: "12",
    title: "12. HTTP Services & JSON APIs",
    bookHref: "../language/12-http-services.html",
    level: 2,
    summary: "Define typed HTTP routes and validate payloads fail-closed at service boundaries.",
    exercise: "Implement `status_label(code: int): text` returning `ok` for `200..299` else `err`.",
    starter: "fn status_label(code: int): text {\n    return `err`\n}\n\nfn main() {\n    print(status_label(200))\n}\n",
    solution: "fn status_label(code: int): text {\n    if code >= 200 && code < 300 { return `ok` }\n    return `err`\n}\n\nfn main() {\n    print(status_label(200))\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(status_label(200) == `ok` && status_label(204) == `ok` && status_label(500) == `err`, `status_label check`)\n    print(`TOUR_PASS_12`)\n}\n",
    expect: "TOUR_PASS_12",
  },
  {
    id: "13",
    title: "13. GPU Compute Kernels",
    bookHref: "../language/13-gpu-kernels.html",
    level: 3,
    summary: "Write portable `@gpu` data-parallel kernels targeting WGSL, SPIR-V, PTX, and HIP.",
    exercise: "Implement `saxpy_step(a: int, x: int, y: int): int` computing `a * x + y`.",
    starter: "fn saxpy_step(a: int, x: int, y: int): int {\n    return 0\n}\n\nfn main() {\n    print(`{saxpy_step(2, 5, 3)}`)\n}\n",
    solution: "fn saxpy_step(a: int, x: int, y: int): int {\n    return a * x + y\n}\n\nfn main() {\n    print(`{saxpy_step(2, 5, 3)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(saxpy_step(2, 5, 3) == 13, `saxpy_step must compute a * x + y`)\n    print(`TOUR_PASS_13`)\n}\n",
    expect: "TOUR_PASS_13",
  },
  {
    id: "14",
    title: "14. Embedded MCUs & Bare-Metal",
    bookHref: "../language/14-embedded-mcus.html",
    level: 3,
    summary: "Target ARM Cortex-M and RISC-V with static slab arenas and pluggable `boards/*.toml`.",
    exercise: "Implement `saturate_u8(v: int): int` clamping into `0..255`.",
    starter: "fn saturate_u8(v: int): int {\n    return v\n}\n\nfn main() {\n    print(`{saturate_u8(300)}`)\n}\n",
    solution: "fn saturate_u8(v: int): int {\n    if v < 0 { return 0 }\n    if v > 255 { return 255 }\n    return v\n}\n\nfn main() {\n    print(`{saturate_u8(300)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(saturate_u8(-1) == 0 && saturate_u8(128) == 128 && saturate_u8(300) == 255, `saturate_u8 bounds`)\n    print(`TOUR_PASS_14`)\n}\n",
    expect: "TOUR_PASS_14",
  },
  {
    id: "15",
    title: "15. Distributed Stages & Checkpoints",
    bookHref: "../language/15-distributed-stages.html",
    level: 3,
    summary: "Partition pipelines with `@stage`, persist resumable state with `@checkpoint`, and trace with `@span`.",
    exercise: "Implement `next_epoch(epoch: int, ok: bool): int` incrementing only when `ok` is `true`.",
    starter: "fn next_epoch(epoch: int, ok: bool): int {\n    return epoch\n}\n\nfn main() {\n    print(`{next_epoch(4, true)}`)\n}\n",
    solution: "fn next_epoch(epoch: int, ok: bool): int {\n    if ok { return epoch + 1 }\n    return epoch\n}\n\nfn main() {\n    print(`{next_epoch(4, true)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(next_epoch(4, true) == 5 && next_epoch(4, false) == 4, `next_epoch check`)\n    print(`TOUR_PASS_15`)\n}\n",
    expect: "TOUR_PASS_15",
  },
  {
    id: "16",
    title: "16. Native Algorithms & Sorting",
    bookHref: "../language/16-native-algorithms.html",
    level: 2,
    summary: "Use built-in `std/sort` radix sort and `std/search` cache-friendly lookups.",
    exercise: "Implement `max_pair(a: int, b: int): int` returning the larger integer.",
    starter: "fn max_pair(a: int, b: int): int {\n    return a\n}\n\nfn main() {\n    print(`{max_pair(3, 9)}`)\n}\n",
    solution: "fn max_pair(a: int, b: int): int {\n    if b > a { return b }\n    return a\n}\n\nfn main() {\n    print(`{max_pair(3, 9)}`)\n}\n",
    grader: "\nfn __tour_grade() {\n    assert(max_pair(3, 9) == 9 && max_pair(7, 2) == 7, `max_pair check`)\n    print(`TOUR_PASS_16`)\n}\n",
    expect: "TOUR_PASS_16",
  },
];

const passed = new Set();
let currentIdx = 0;

function activeEditorSource(fallback) {
  const hook = window.__PRPL_IDE__;
  const model = hook?.state?.editor?.getModel?.();
  return model ? model.getValue() : fallback;
}

function loadIntoEditor(code, level) {
  window.location.hash = encodeShareSnippet(code, level);
}

function renderChapter(idx) {
  currentIdx = Math.max(0, Math.min(TOUR_CHAPTERS.length - 1, idx));
  const ch = TOUR_CHAPTERS[currentIdx];
  const sel = document.getElementById("tour-select");
  if (sel) sel.value = ch.id;
  const title = document.getElementById("tour-title");
  if (title) title.textContent = ch.title;
  const link = document.getElementById("tour-book-link");
  if (link) link.href = ch.bookHref;
  const summary = document.getElementById("tour-summary");
  if (summary) summary.textContent = ch.summary;
  const exercise = document.getElementById("tour-exercise");
  if (exercise) exercise.textContent = ch.exercise;
  const deep = document.getElementById("tour-deeplink");
  if (deep) deep.href = encodeShareSnippet(ch.starter, ch.level);
  const progress = document.getElementById("tour-progress");
  if (progress) progress.textContent = `${passed.size} / ${TOUR_CHAPTERS.length} graded`;
  const prevBtn = document.getElementById("tour-prev");
  if (prevBtn) prevBtn.disabled = currentIdx === 0;
  const nextBtn = document.getElementById("tour-next");
  if (nextBtn) nextBtn.disabled = currentIdx === TOUR_CHAPTERS.length - 1;
  const badge = document.getElementById("tour-grade-status");
  if (badge) {
    badge.textContent = passed.has(ch.id) ? "PASS" : "Not graded";
    badge.className = passed.has(ch.id) ? "pill on" : "pill off";
  }
}

async function gradeCurrentChapter() {
  const ch = TOUR_CHAPTERS[currentIdx];
  const badge = document.getElementById("tour-grade-status");
  const outEl = document.getElementById("tour-grade-output");
  if (badge) { badge.textContent = "Grading…"; badge.className = "pill off"; }
  const userSrc = activeEditorSource(ch.starter);
  const combined = userSrc.replace(/\bfn\s+main\s*\(/, "fn __user_main(") + ch.grader + "\nfn main() { __tour_grade() }\n";
  try {
    const res = await runInWorker({
      kind: "vm",
      source: combined,
      fileName: `tour_${ch.id}.prpl`,
      level: ch.level,
      files: { [`tour_${ch.id}.prpl`]: combined },
      args: [],
    });
    const stdout = String(res?.stdout || "");
    const stderr = String(res?.stderr || "");
    const ok = res?.ok !== false && stdout.includes(ch.expect);
    if (ok) passed.add(ch.id);
    if (badge) {
      badge.textContent = ok ? "PASS" : "FAIL";
      badge.className = ok ? "pill on" : "pill off";
    }
    if (outEl) outEl.textContent = ok ? `Passed all assertions for ${ch.title}.` : (stderr || stdout || "Assertions did not pass yet.");
    const progress = document.getElementById("tour-progress");
    if (progress) progress.textContent = `${passed.size} / ${TOUR_CHAPTERS.length} graded`;
  } catch (err) {
    if (badge) { badge.textContent = "FAIL"; badge.className = "pill off"; }
    if (outEl) outEl.textContent = String(err);
  }
}

function setTourVisible(show) {
  const docs = document.getElementById("docs");
  const docView = document.getElementById("doc-view");
  const tourPanel = document.getElementById("tour-panel");
  const tourTab = document.getElementById("tab-tour");
  if (!tourPanel || !docView) return;
  if (show && docs) docs.classList.remove("hidden");
  tourPanel.hidden = !show;
  docView.hidden = show;
  if (tourTab) tourTab.classList.toggle("on", show);
  if (show) {
    document.querySelectorAll("#docs .ptabs button:not(#tab-tour)").forEach((b) => b.classList.remove("on"));
  }
}

function initTour() {
  const sel = document.getElementById("tour-select");
  if (!sel) return;
  for (const ch of TOUR_CHAPTERS) {
    const opt = document.createElement("option");
    opt.value = ch.id;
    opt.textContent = ch.title;
    sel.appendChild(opt);
  }
  sel.onchange = () => {
    const idx = TOUR_CHAPTERS.findIndex((c) => c.id === sel.value);
    if (idx >= 0) renderChapter(idx);
  };
  document.getElementById("tour-prev")?.addEventListener("click", () => renderChapter(currentIdx - 1));
  document.getElementById("tour-next")?.addEventListener("click", () => renderChapter(currentIdx + 1));
  document.getElementById("tour-load-starter")?.addEventListener("click", () => {
    const ch = TOUR_CHAPTERS[currentIdx];
    loadIntoEditor(ch.starter, ch.level);
  });
  document.getElementById("tour-load-solution")?.addEventListener("click", () => {
    const ch = TOUR_CHAPTERS[currentIdx];
    loadIntoEditor(ch.solution, ch.level);
  });
  document.getElementById("tour-grade")?.addEventListener("click", () => { gradeCurrentChapter(); });
  document.getElementById("toggle-tour")?.addEventListener("click", () => {
    const panel = document.getElementById("tour-panel");
    setTourVisible(Boolean(panel?.hidden));
  });
  document.getElementById("tab-tour")?.addEventListener("click", () => setTourVisible(true));
  document.querySelectorAll("#docs .ptabs button:not(#tab-tour)").forEach((btn) => {
    btn.addEventListener("click", () => setTourVisible(false));
  });
  renderChapter(0);
  window.__PRPL_TOUR__ = { chapters: TOUR_CHAPTERS, renderChapter, gradeCurrentChapter, setTourVisible };
}

initTour();
