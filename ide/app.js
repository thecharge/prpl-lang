import { checkPrpl, formatPrpl, hoverInfo, runTier0Vm, runWasmJit } from './prpl_engine.js';

const BUILTIN_RECIPES = [
  {
    id: 'squares',
    title: 'Chapter 1: Basics and Functions',
    code: `fn square(n: int): int {
    return n * n
}

let mut sum = 0
for i in 1..6 {
    sum += square(i)
}
assert(sum == 55, "sum of squares 1..5 is 55")
print("sum = {sum}")`,
  },
  {
    id: 'fib',
    title: 'Recursive Fibonacci (WASM-JIT)',
    code: `fn fib(n: int): int {
    if n <= 1 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

let answer = fib(12)
assert(answer == 144, "fib(12) is 144")
print("fib(12) = {answer}")`,
  },
  {
    id: 'clamp',
    title: 'Zero-GC Bounds Guard',
    code: `fn clamp_zero(x: int): int {
    if x < 0 {
        return 0
    }
    return x
}

let a = clamp_zero(-12)
let b = clamp_zero(9)
assert(a == 0, "negative clamps to zero")
print("clamped: {a}, {b}")`,
  },
];

const editor = document.getElementById('editor');
const output = document.getElementById('output');
const statusEl = document.getElementById('status');
const hoverEl = document.getElementById('hover-doc');
const modeSel = document.getElementById('mode');
const recipeSel = document.getElementById('recipe');

let kbEntries = [];

async function init() {
  try {
    const resp = await fetch('../docs/kb.json');
    if (resp.ok) kbEntries = await resp.json();
  } catch { /* offline / standalone mode */ }

  BUILTIN_RECIPES.forEach((r, idx) => {
    const opt = document.createElement('option');
    opt.value = String(idx);
    opt.textContent = r.title;
    recipeSel.appendChild(opt);
  });
  editor.value = BUILTIN_RECIPES[0].code;

  recipeSel.addEventListener('change', () => {
    const r = BUILTIN_RECIPES[Number(recipeSel.value)];
    if (r) { editor.value = r.code; runCurrent(); }
  });
  document.getElementById('btn-run').addEventListener('click', runCurrent);
  document.getElementById('btn-fmt').addEventListener('click', () => {
    editor.value = formatPrpl(editor.value);
    statusEl.textContent = 'Formatted to canonical PRPL form.';
  });
  document.getElementById('btn-check').addEventListener('click', () => {
    const res = checkPrpl(editor.value);
    renderResult({ ...res, mode: 'Static Check', stdout: res.ok ? 'OK: zero diagnostics.' : '', elapsedMs: 0 });
  });
  editor.addEventListener('keyup', updateHover);
  editor.addEventListener('click', updateHover);
  await runCurrent();
}

function updateHover() {
  const pos = editor.selectionStart || 0;
  const text = editor.value;
  let start = pos, end = pos;
  while (start > 0 && /[A-Za-z0-9_]/.test(text[start - 1])) start--;
  while (end < text.length && /[A-Za-z0-9_]/.test(text[end])) end++;
  const word = text.slice(start, end);
  const info = word ? hoverInfo(word, kbEntries) : null;
  hoverEl.textContent = info || 'Move cursor onto any keyword (`fn`, `let`, `for`, `assert`, `print`) for docs.';
}

async function runCurrent() {
  const mode = modeSel.value;
  const res = mode === 'wasm' ? await runWasmJit(editor.value) : runTier0Vm(editor.value);
  renderResult(res);
}

function renderResult(res) {
  if (res.ok) {
    output.classList.remove('diag-err');
    output.textContent = res.stdout || '(no stdout)';
    const extra = res.wasmBytes ? ` • ${res.wasmBytes} bytes .wasm • compile ${res.compileMs} ms` : '';
    statusEl.textContent = `${res.mode} • OK in ${res.elapsedMs} ms${extra}`;
  } else {
    output.classList.add('diag-err');
    output.textContent = res.diagnostics.map((d) => `line ${d.line}: ${d.code}: ${d.message}`).join('\n');
    statusEl.textContent = `${res.mode} • ${res.diagnostics.length} diagnostic(s)`;
  }
}

init();
