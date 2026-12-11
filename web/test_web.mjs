import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { checkPrpl, compilePrplToWasm, formatPrpl, hoverInfo, runTier0Vm, runWasmJit } from './prpl_engine.js';

const SAMPLES = [
  {
    name: 'squares loop',
    src: `fn square(n: int): int {\n    return n * n\n}\nlet mut sum = 0\nfor i in 1..6 {\n    sum += square(i)\n}\nassert(sum == 55, "sum")\nprint("sum = {sum}")\n`,
    want: 'sum = 55\n',
  },
  {
    name: 'recursive fibonacci',
    src: `fn fib(n: int): int {\n    if n <= 1 {\n        return n\n    }\n    return fib(n - 1) + fib(n - 2)\n}\nlet f = fib(10)\nprint("fib={f}")\n`,
    want: 'fib=55\n',
  },
  {
    name: 'while loop and clamp',
    src: `fn clamp_zero(x: int): int {\n    if x < 0 {\n        return 0\n    }\n    return x\n}\nlet mut n = 3\nlet mut acc = 0\nfor n > 0 {\n    acc += n\n    n -= 1\n}\nprint("acc={acc} clamp={clamp_zero(-5)}")\n`,
    want: 'acc=6 clamp=0\n',
  },
];

test('Tier-0 VM and Browser WASM-JIT match byte-for-byte across recipes', async () => {
  for (const sample of SAMPLES) {
    const vm = runTier0Vm(sample.src);
    assert.equal(vm.ok, true, `${sample.name} VM failed: ${JSON.stringify(vm.diagnostics)}`);
    assert.equal(vm.stdout, sample.want);

    const wasmBytes = compilePrplToWasm(sample.src);
    assert.deepEqual(Array.from(wasmBytes.slice(0, 8)), [0, 97, 115, 109, 1, 0, 0, 0]);

    const jit = await runWasmJit(sample.src);
    assert.equal(jit.ok, true, `${sample.name} WASM-JIT failed: ${JSON.stringify(jit.diagnostics)}`);
    assert.equal(jit.stdout, vm.stdout);
    assert.ok(jit.wasmBytes > 32);
  }
});

test('formatter is idempotent, diagnostics catch syntax errors, and kb.json hover works', () => {
  const messy = 'fn a(x: int): int {\nreturn x + 1\n}\n';
  const once = formatPrpl(messy);
  assert.equal(formatPrpl(once), once);

  const bad = checkPrpl('let x = "unterminated');
  assert.equal(bad.ok, false);
  assert.equal(bad.diagnostics[0].code, 'E001');

  const kb = JSON.parse(fs.readFileSync(new URL('../docs/kb.json', import.meta.url), 'utf8'));
  assert.ok(Array.isArray(kb) && kb.length >= 10);
  assert.ok(hoverInfo('fn', kb).includes('function'));
  assert.ok(hoverInfo('Basics', kb).includes('Basics'));
});
