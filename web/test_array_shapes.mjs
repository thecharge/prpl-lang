import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const source = readFileSync(new URL("../tests/language/array_shapes.prpl", import.meta.url), "utf8");
const simulation = readFileSync(new URL("../tests/language/simulation.prpl", import.meta.url), "utf8");

function referenceWord(index) {
  const mask = (x) => BigInt.asUintN(64, x);
  const start = mask(17n + BigInt(index + 1) * 11400714819323198485n);
  const first = mask((start ^ (start >> 30n)) * 13787848793156543929n);
  const second = mask((first ^ (first >> 27n)) * 10723151780598845931n);
  return second ^ (second >> 31n);
}
const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const { bad, wrong, valid } = await page.evaluate(async (source) => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return {
      bad: bridge.runPrplTool("check", "let m: int[N,N] = [[2,3]]\n", { level: 2 }),
      wrong: bridge.runPrplVm("let a: int[] = [1]\nlet b: int[2] = a\n", { level: 2 }),
      valid: bridge.runPrplVm(source, { level: 2 }),
    };
  }, source);
  assert.equal(bad.exit_code, 3);
  assert.equal(bad.diagnostics[0].code, "E005");
  assert.equal(wrong.exit_code, 2);
  assert.match(wrong.stderr, /F009/);
  assert.equal(valid.exit_code, 0, valid.stderr);
  assert.deepEqual(valid.stdout.trimEnd().split("\n").map(line => JSON.parse(line)), [
    [4, 6], [1, 2, 3, 4], [], [[], []], [[], []], [[3, 6, 9], [4, 8, 12]],
    [[8, 6, 4], [7, 4, 1]], [18, 9, 6], [2, 4, 6],
    [[[22, 33], [26, 39], [34, 51]], [[55, 77], [65, 91], [85, 119]]], [1, 2],
  ]);
  console.log("Chromium rejected invalid array shapes and replayed all ten results.");
  const views = readFileSync(new URL("../tests/language/array_views.prpl", import.meta.url), "utf8");
  const results = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [
    "use `std/array` as num\nlet a = num.array([1])\nprint(num.assign(num.broadcast_to(a,[2]),[1,2]))\n",
    views,
    "use `std/array` as num\nprint(num.array([[1,2],[3]]))\n",
    "use `std/array` as num\nprint(num.uniform(num.default_rng(1),-1,2))\n",
  ]);
  assert.equal(results[0].exit_code, 2);
  assert.match(results[0].stderr, /F009.*overlap/);
  assert.equal(results[1].exit_code, 0, results[1].stderr);
  for (const result of results.slice(2)) {
    assert.equal(result.exit_code, 2, result.stderr);
    assert.match(result.stderr, /F009/);
  }
  assert.equal(results[1].stdout, [
    "i64 [2, 3] [24, 8] copied", "16 [3, 2] [-8, 24] shared", "[3, 6, 2, 5, 1, 4]",
    "[7, 2, 8, 9, 5, 10] copied", "[[1, 2, 3], [4, 5, 6]]", "[1, 2, 3, 4, 5, 6]",
    "[0, 8] [1.5, 2.5, 1.5, 2.5, 1.5, 2.5]", "[0, 2] []", "",
  ].join("\n"));
  console.log("Chromium rejected overlapping writes and reproduced all eight view outputs.");
  const selection = readFileSync(new URL("../tests/language/array_selection.prpl", import.meta.url), "utf8");
  const selectionRuns = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [selection, ...[
    "num.reshape(a,[2,-1])",
    "num.reshape(a,[-1,-1])",
    "num.reshape(num.array([]),[0,-1])",
    "num.slice(a,0,2,-1,0)",
    "num.slice(a,0,0,2,9223372036854775807)",
    "num.slice(a,1,1,2,1)",
    "num.take(num.array([3,4]),[2])",
    "num.take(a,[0,-4])",
    "num.mask(num.array([1,2]),[true])",
    "num.assign(num.broadcast_to(num.array([5]),[4]),[1,2,3,4])",
  ].map(expr => "use `std/array` as num\nlet a = num.array([2,3,5])\nprint(" + expr + ")\n")]);
  const [selected, ...errors] = selectionRuns;
  assert.equal(selected.exit_code, 0, selected.stderr);
  assert.equal(selected.stdout, [
    "[2, 3] [24, 8] shared [1, 2, 3, 4, 5, 6]", "[4] copied [1, 3, 2, 4]", "[-8] shared [5, 3, 2]",
    "24 shared [4, 5, 6]", "[24, -16] [3, 1, 6, 4]", "[4] copied [4, 1, 6, 1]", "[2] copied [3, 4]",
    "[0] shared [5, 5, 5, 5]", "[2, 0] shared []", "[0] i64 []", "[3, 2] copied [4, 5, 6, 1, 2, 3]",
    "f64 [0.75, 0.25, 0.75]", "",
  ].join("\n"));
  for (const result of errors) {
    assert.equal(result.exit_code, 2, result.stderr);
    assert.match(result.stderr, /F009.*line 3/);
    assert.equal(result.stdout, "");
  }
  console.log("Chromium checked twelve selection outputs and ten rejected operations.");
  const sequences = readFileSync(new URL("../tests/language/array_sequences.prpl", import.meta.url), "utf8");
  const [coords, ...rejected] = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [sequences, ...[
    "num.arange(1,2,0)",
    "num.arange(-9223372036854775807,9223372036854775807,1)",
    "num.linspace(0.0,5.0,-1,false)",
    "num.meshgrid(a,a,`zz`)",
    "num.meshgrid(num.eye(2,2),a,`xy`)",
    "num.diag(num.eye(2,2),1)",
    "num.diag(a,9223372036854775807)",
    "num.eye(-1,2)",
    "num.zeros([9223372036854775807,2])",
    "num.linspace(0.0, math.exp(1000.0),2,true)",
  ].map(expr => "use `std/array` as num\nuse `std/math`\nlet a = num.array([1,2])\nprint(" + expr + ")\n")]);
  assert.equal(coords.exit_code, 0, coords.stderr);
  assert.equal(coords.stdout, [
    "[2, 0] [0, 8] f64 []", "i64 [5, 3, 1]", "[]", "[-9223372036854775807, 0]", "[9223372036854775807, 0]",
    "[0.0, 3.0, 6.0] [0.0, 2.0, 4.0]", "[3.0] []", "[3, 2] [0, 8] [8, 0] shared shared",
    "[4, 5, 4, 5, 4, 5] [0.0, 0.0, 3.0, 3.0, 6.0, 6.0]", "[2, 3] [8, 0] [0, 8] i64 f64",
    "[4, 4, 4, 5, 5, 5] [0.0, 3.0, 6.0, 0.0, 3.0, 6.0]", "[3, 3] [0, 4, 0, 0, 0, 5, 0, 0, 0]",
    "[0, 0, 0, 5, 0, 0, 0, 4, 0]", "[2, 3] [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]", "8 [0, -8] [5, 4, 5, 4, 5, 4]",
    "[0.0, 0.0]", "",
  ].join("\n"));
  for (const result of rejected) {
    assert.equal(result.exit_code, 2, result.stderr);
    assert.match(result.stderr, /F009.*line 4/);
    assert.equal(result.stdout, "");
  }
  console.log("Chromium checked sixteen grid outputs and rejected ten invalid constructors.");
  const widths = readFileSync(new URL("../tests/language/array_widths.prpl", import.meta.url), "utf8");
  const [values, ...invalid] = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [widths, ...[
    "num.full([2],128,`i8`)",
    "num.full([0],-129,`i8`)",
    "num.ones([1],`bogus`)",
    "num.astype(num.array([-1]),`u8`)",
    "num.full([2],256,`u8`)",
    "num.full([2],65536,`u16`)",
    "num.full([1],-32769,`i16`)",
    "num.full([1],-2147483649,`i32`)",
    "num.full([1],4294967296,`u32`)",
    "num.astype(num.array([0.1]),`f32`)",
    "num.full([1],1e308,`f32`)",
    "num.assign(num.ones([1],`u8`),[256])",
    "num.view(num.ones([3],`i32`),2,[1],[4])",
    "num.astype(num.zeros([0]),`i32`)",
  ].map(expr => "use `std/array` as num\nprint(" + expr + ")\n")]);
  assert.equal(values.exit_code, 0, values.stderr);
  assert.equal(values.stdout, [
    "i32 [3, 2] [4, 12] [1, 4, 2, 5, 3, 6]",
    "i32 shared [1, 2]",
    "u8 [2] [1] [1, 1]",
    "i8 [-128, -128]",
    "[2] [-32768, 32767]",
    "[2] [65535]",
    "[4] 4294967295 [4294967295]",
    "f32 [2] [4] [0.0, 0.0]",
    "4 [-4] [8.0, 7.0]",
    "[3.5, 2.5] [7.0, 8.0]",
    "i32 [4] copied [1, 4, 2, 5, 3, 6]",
    "[1, 6]",
    "[-128]",
    "[0, 3] [3, 1] []",
    "[0, 0, 0, 1, 0, 0, 0, 1, 0]",
    "[1.0, 1.0]",
    "[-32768, 32767]",
    "[7.0, 8.0]",
    "",
  ].join("\n"));
  for (const result of invalid) {
    assert.equal(result.exit_code, 2, result.stderr);
    assert.match(result.stderr, /F009.*line 2/);
    assert.equal(result.stdout, "");
  }
  console.log("Chromium checked eighteen width results and rejected fourteen invalid requests.");
  const arithmetic = readFileSync(new URL("../tests/language/array_arithmetic.prpl", import.meta.url), "utf8");
  const arithmeticErrors = [
    ["num.add(num.full([1],127,`i8`),1)", "F002"],
    ["num.subtract(num.full([1],-128,`i8`),1)", "F002"],
    ["num.power(num.full([1],2,`i8`),7)", "F002"],
    ["num.abs(num.full([1],-128,`i8`))", "F002"],
    ["num.power(a,-1)", "F002"],
    ["num.multiply(a,9223372036854775807)", "F002"],
    ["num.divide(a,0.0)", "F004"],
    ["num.divide(num.array([9007199254740993]),1)", "F009"],
    ["num.add(a,num.ones([2],`u8`))", "F009"],
    ["num.clip(a,5,2)", "F009"],
    ["num.stack(a,num.array([1]),0)", "F009"],
    ["num.concatenate(a,num.array([[1,2]]),0)", "F009"],
    ["num.where([true,false,true],a,0)", "F009"],
    ["num.add(a,1.0)", "E009"],
    ["num.isnan(null)", "E005"],
    ["num.isfinite(num.array([null]))", "E005"],
    ["num.multiply(num.ones([0],`u8`),256)", "F009"],
  ];
  const [computed, ...denied] = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [arithmetic, ...arithmeticErrors.map(([expr]) =>
    "use `std/array` as num\nlet a = num.array([1,2])\nprint(" + expr + ")\n")]);
  assert.equal(computed.exit_code, 0, computed.stderr);
  const outputs = computed.stdout.trimEnd().split("\n");
  const arithmeticExpected = [
    "[1.0, 4.0, 9.0, 16.0, 25.0, 36.0, 49.0]",
    "[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]",
    "f32 [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]",
    "[2, 2] [8, 10, 12, 15]",
    "[-2, -1, 0]",
    "[1, 8, 27]",
    "[1, 0, 1]",
    "[1.5, 2.5]",
    "[2, 3, 5]",
    "[2] [7, 9]",
    "[3, 2] [1, 3, 2, 2, 3, 1]",
    "[3, 4] [1, 3, 1, 3, 2, 2, 2, 2, 3, 1, 3, 1]",
    "[4, 10, 4, 15]",
    "[0.0, 1.0]",
    "[1.0, -1.0]",
    null,
    "[0.0, 1.0]",
    "[true, false, false, false]",
    "[false, false, true, true]",
    "[true, false]",
    "[true, false, false]",
    "[]",
    "[true]",
    null,
    "[0.0, 2.0, 3.0]",
    "[true, true]",
    "[1.0, 0.0, 0.0, 1.0]",
    "[]",
    "[8, 10, 12, 15]",
    "[1, -1]",
  ];
  assert.equal(outputs.length, arithmeticExpected.length);
  arithmeticExpected.forEach((value, i) => {
    if (value !== null) assert.equal(outputs[i], value);
  });
  const bits = n => new BigUint64Array(new Float64Array([n]).buffer)[0];
  for (const [i, expected] of [[15, [1, Math.E]], [23, [Math.log(1 - 2**-53), Math.log(1 + 2**-52)]]]) {
    const actual = JSON.parse(outputs[i]);
    assert.equal(actual.length, expected.length);
    expected.forEach((ref, j) => assert.ok(Math.abs(Number(bits(actual[j]) - bits(ref))) <= 2));
  }
  denied.forEach((result, i) => {
    const [expr, code] = arithmeticErrors[i];
    assert.equal(result.exit_code, code.startsWith("E") ? 3 : 2, expr + result.stderr);
    assert.match(result.stderr, new RegExp(code + ".*line 3"));
    assert.equal(result.stdout, "");
  });
  console.log("Chromium checked thirty arithmetic outputs and seventeen rejected operations.");
  const reductionSource = readFileSync(new URL("../tests/language/array_reductions.prpl", import.meta.url), "utf8");
  const invalidReductions = [
    ["num.min(num.zeros([0]),0)", "F009"],
    ["num.max(num.zeros([1,0]),1)", "F009"],
    ["num.mean(num.zeros([0]),0)", "F009"],
    ["num.argmin(num.zeros([0]),0)", "F009"],
    ["num.argmax(num.zeros([0]),0)", "F009"],
    ["num.var(a,0,-1)", "F009"],
    ["num.std(a,0,2)", "F009"],
    ["num.sum(a,1)", "F009"],
    ["num.cumsum(a,-1)", "F009"],
    ["num.sum(num.array([9223372036854775807,1]),0)", "F002"],
    ["num.cumsum(num.array([9223372036854775807,1]),0)", "F002"],
    ["num.mean(num.array([9007199254740993]),0)", "F009"],
    ["num.std(a,0,true)", "E005"],
    ["num.mean(a)", "E005"],
  ];
  const [reduced, ...reductionErrors] = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [reductionSource, ...invalidReductions.map(([expr]) =>
    "use `std/array` as num\nlet a = num.array([1,2])\nprint(" + expr + ")\n")]);
  assert.equal(reduced.exit_code, 0, reduced.stderr);
  assert.deepEqual(reduced.stdout.trimEnd().split("\n"), [
    "[2] i64 [4, 6]",
    "[2, 2] [1, 3, 3, 7]",
    "[3, 4, 4, 6]",
    "[] f64 [126.5]",
    "[253] [126, 253]",
    "[1.0] [2.0]",
    "[1.0]",
    "[1] [0]",
    "[1] [-2]",
    "[0.0, 0.0, 0.0]",
    "[2.0]",
    "[1, 1] [0, 0]",
    "[3.5, 3.5] [0.0, 0.0]",
    "[true] [true]",
    "[1] [1]",
    "[false] [true]",
    "[6, 9, 24, 27] [0, 1, 2, 4, 6, 9, 6, 7, 14, 16, 24, 27]",
    "[3, 7]",
  ]);
  reductionErrors.forEach((result, i) => {
    const [expr, code] = invalidReductions[i];
    assert.equal(result.exit_code, code.startsWith("E") ? 3 : 2, expr + result.stderr);
    assert.match(result.stderr, new RegExp(code + ".*line 3"));
    assert.equal(result.stdout, "");
  });
  console.log("Chromium checked eighteen reduction results and fourteen rejected operations.");
  const ordering = readFileSync(new URL("../tests/language/array_order.prpl", import.meta.url), "utf8");
  const products = readFileSync(new URL("../tests/language/array_products.prpl", import.meta.url), "utf8");
  const matrixFailures = [
    ["num.quantile(a,-0.01,0)", "F009"],
    ["num.quantile(a,1.1,0)", "F009"],
    ["num.quantile(num.zeros([0]),0.5,0)", "F009"],
    ["num.quantile(num.array([9007199254740993]),0.5,0)", "F009"],
    ["num.sort(a,-1)", "F009"],
    ["num.argsort(a,1)", "F009"],
    ["num.unique(true)", "E005"],
    ["num.quantile(a,true,0)", "E005"],
    ["num.sort(a,true)", "E005"],
    ["num.argsort(a)", "E005"],
    ["num.dot(a,num.array([1]))", "F009"],
    ["num.dot(a,num.array([[1,2]]))", "F009"],
    ["num.dot(a,num.astype(a,`i8`))", "F009"],
    ["num.dot(a,num.array([1,9223372036854775807]))", "F002"],
    ["num.dot(a,num.array([9223372036854775807,1]))", "F002"],
    ["num.matmul(a,a)", "F009"],
    ["num.matmul(num.zeros([1,3]),num.zeros([2,4]))", "F009"],
    ["num.matmul(num.zeros([2,2,2]),num.zeros([3,2,2]))", "F009"],
    ["num.matmul(num.array([[9223372036854775807]]),num.array([[2]]))", "F002"],
    ["num.matmul(a,true)", "E005"],
    ["num.dot(a)", "E005"],
  ];
  const [sorted, multiplied, ...matrixErrors] = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [ordering, products, ...matrixFailures.map(([expr]) =>
    "use `std/array` as num\nlet a = num.array([1,2])\nprint(" + expr + ")\n")]);
  assert.equal(sorted.exit_code, 0, sorted.stderr);
  assert.equal(multiplied.exit_code, 0, multiplied.stderr);
  assert.deepEqual((sorted.stdout + multiplied.stdout).trimEnd().split("\n"), [
    "[1, 2, 0] [2, 5, 9]",
    "[9, 2, 5]",
    "[1, 0, 1, 1, 5, 2, 3, 5, 3] [1, 2, 0, 2, 0, 1, 0, 1, 2]",
    "[0, 1, 3, 1, 2, 5, 1, 3, 5] [1, 0, 2, 0, 2, 1, 2, 0, 1]",
    "[2.0]",
    "[1.0, 2.5, 1.5] [4.0, 3.5, 2.0]",
    "[0.0]",
    "[2.0] [9.0]",
    "u8 [2, 4] i64 [1, 2]",
    "[0, 1, 2, 3, 5] [2, 6, 2, 4, 4]",
    "[3, 1, 0, 2] [false, false, true, true]",
    "[true] [1, 1, 2]",
    "[3, 0] [] []",
    "[9007199254740992, 9007199254740993]",
    "[] i64 [23]",
    "[2, 2, 2] [1, 2, 3, 4, 5, 6, 7, 8]",
    "[2, 3, 2, 2] [4, 7, 8, 15, 16, 19, 36, 43, 28, 31, 64, 71, 12, 23, 16, 31, 56, 67, 76, 91, 100, 111, 136, 151]",
    "[14, 32, 32, 77]",
    "[10, 28, 28, 73]",
    "i64 [32258]",
    "f64 [8.5]",
    "[0.0, 0.0, 0.0, 0.0, 0.0, 0.0]",
    "[0, 2, 3]",
    "[2.0]",
    "[0.0]",
  ]);
  matrixErrors.forEach((result, i) => {
    const [expr, code] = matrixFailures[i];
    assert.equal(result.exit_code, code.startsWith("E") ? 3 : 2, expr + result.stderr);
    assert.match(result.stderr, new RegExp(code + ".*line 3"));
    assert.equal(result.stdout, "");
  });
  console.log("Chromium checked 25 ordering and product results and 21 error cases.");
  const npy = readFileSync(new URL("../tests/language/array_npy.prpl", import.meta.url), "utf8");
  function packet(dtype, data) {
    const header = "{'shape': (2,), 'descr': '" + dtype + "', 'fortran_order': False, }";
    const bytes = [147, 78, 85, 77, 80, 89, 1, 0, 118, 0,
      ...Buffer.from(header.padEnd(117) + "\n"), ...data];
    return "use `std/array` as num\nprint(num.values(num.load(" + JSON.stringify(bytes) + ")))\n";
  }
  const [object, short, foreign, roundTrip] = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [packet("|O", []), packet("<i4", [0]), packet(">i2", [255, 254, 0, 3]), npy]);
  for (const result of [object, short]) {
    assert.equal(result.exit_code, 2, result.stderr);
    assert.match(result.stderr, /F009.*NPY.*line 2/);
    assert.equal(result.stdout, "");
  }
  assert.equal(foreign.exit_code, 0, foreign.stderr);
  assert.equal(foreign.stdout, "[-2, 3]\n");
  assert.equal(roundTrip.exit_code, 0, roundTrip.stderr);
  assert.deepEqual(roundTrip.stdout.trimEnd().split("\n"), [
    "136 [147, 78, 85, 77, 80, 89, 1, 0, 118, 0] [3, 0, 0, 0, 4, 0, 0, 0]",
    "[2] i32 [3, 4]",
    "[2, 2] f64 [3.0, 4.25, 1.5, 2.0]",
    "[3, 0] f64 []",
    "[] i64 [25]",
  ]);
  console.log("Chromium checked NPY bytes, endian conversion, empty and scalar arrays and two invalid inputs.");
  const sq8 = readFileSync(new URL("../tests/language/array_sq8.prpl", import.meta.url), "utf8");
  const invalidBounds = ["[0.5],1.0,1.0", "[0.5],-1e308,1e308", "[0.5],0.0,1e-310", "[true],0.0,1.0"];
  const quantized = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [...invalidBounds.map(args => "use `std/array` as num\nprint(num.quantize_sq8(" + args + "))\n"), sq8]);
  const recovered = quantized.pop();
  quantized.forEach((result, i) => {
    assert.match(result.stderr, i === 3 ? /E005.*line 2/ : /F009.*line 2/);
    assert.equal(result.stdout, "");
    assert.notEqual(result.exit_code, 0);
  });
  assert.equal(recovered.exit_code, 0, recovered.stderr);
  const bytes8 = "[-127, -127, -127, -126, -126, -1, 0, 0, 1, 2, 126, 127, 127, 127]";
  assert.deepEqual(recovered.stdout.trimEnd().split("\n"), [
    bytes8, bytes8, "144408 144408", "[-127, 0, 127]", "[-127, -127, 0, 127]", "[]",
  ]);
  console.log("Chromium checked SQ8 rounding, saturation and recovery after four bad inputs.");
  const odd = readFileSync(new URL("../tests/language/array_odd.prpl", import.meta.url), "utf8");
  const scalar = await page.evaluate(async (program) =>
    (await import("./wasm-bridge.js")).runPrplVm(program, { level: 2 }), odd);
  assert.equal(scalar.exit_code, 0, scalar.stderr);
  assert.equal(scalar.stdout, "true\n".repeat(14));
  console.log("Chromium matched all fourteen scalar and array pairs at odd length seven.");
  const units = readFileSync(new URL("../tests/language/array_units.prpl", import.meta.url), "utf8");
  const quantities = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, [...[
    "let distance: float<s> = sum(xs)",
    "let duration: float<s> = mean(xs)",
    "let seconds: float<s> = xs.sum()",
    "print(sum(xs) + 1.0<s>)",
    "print(mean(xs) + 1.0<s>)",
  ].map(expr => "let xs = [1.0<m>, 2.0<m>]\n" + expr + "\n"), units]);
  const compatible = quantities.pop();
  for (const result of quantities) {
    assert.equal(result.exit_code, 3, result.stderr);
    assert.match(result.stderr, /E012.*line 2/);
  }
  assert.equal(compatible.exit_code, 0, compatible.stderr);
  assert.equal(compatible.stdout, "3.0 m 1.5 m 3.0 m\n1.5 s 0.5 s\n2.0\n6.0 m/s 3.0 m/s\n0\n2.0 2.0\n");
  console.log("Chromium preserved distance, duration and velocity and refused five unit mismatches.");
  const replay = await page.evaluate(async (program) =>
    (await import("./wasm-bridge.js")).runPrplVm(program, { level: 2 }), simulation);
  assert.equal(replay.exit_code, 0, replay.stderr);
  const [words, unit, z, again, tail, head, negative, zero, empty, samples] =
    replay.stdout.trimEnd().split("\n").map(line => JSON.parse(line));
  assert.deepEqual(words, Array.from({ length: 64 }, (_, i) => Number(referenceWord(i) >> 32n)));
  assert.deepEqual(head.concat(tail), words);
  assert.deepEqual(unit, Array.from({ length: 1024 }, (_, i) => Number(referenceWord(i) >> 11n) / 2**53));
  assert.deepEqual(negative, [3839455607, 3919575143, 942667852]);
  assert.deepEqual(zero, [0]);
  assert.deepEqual(empty, []);
  assert.equal(z.length, 64);
  assert.deepEqual(again, z);
  assert.equal(samples.length, 1024);
  assert.deepEqual(samples.slice(0, 64), z);
  const u = i => Number(referenceWord(i) >> 11n) / 2**53;
  const reference = samples.map((value, i) => {
    const ref = Math.sqrt(-2 * Math.log(1 - u(2*i))) * Math.cos(2 * Math.PI * u(2*i+1));
    assert.ok(Math.abs(value - ref) <= 2e-14);
    return ref;
  });
  const mean = values => values.reduce((a, b) => a + b, 0) / values.length;
  const variance = values => {
    const center = mean(values);
    return mean(values.map(v => (v - center)**2));
  };
  for (const stat of [mean, variance]) {
    assert.ok(Math.abs(stat(samples) - stat(reference)) <= 5e-14);
  }
  console.log("Chromium matched the seed stream, 1,024 uniforms, 1,024 normals and both moments.");
} finally {
  await browser.close();
  server.close();
}
