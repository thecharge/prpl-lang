"""Check the packed arithmetic in a generated translation unit and its own symbols."""

import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import unittest


CLI = Path(sys.argv.pop(1)).resolve()
FIXTURE = Path("tests/language/array_simd.prpl").resolve()
QUANTIZE = Path("tests/language/array_sq8.prpl").resolve()
PROBE = Path(__file__).with_name("array_simd.c").resolve()


def expected():
    def dot(a, b):
        return sum(x * y for x, y in zip(a, b, strict=True))

    data = [i % 251 - 125 for i in range(132)]
    weights = [i % 19 - 9 for i in range(132)]
    lines = []
    for n in (0, 1, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129):
        left = data[1:n + 1]
        right = weights[3:n + 3]
        lines.append(f"[{dot(left, right)}] [{dot(left[::-1], right)}] [{dot(left, left)}]")
    lines.append(f"{dot(data, weights)} {dot(data, data)}")
    return "".join(line + "\n" for line in lines)


def instruction(symbol, assembly, pattern):
    if not re.search(rf"^[0-9a-f]+ <{symbol}>:$", assembly, re.M):
        raise ValueError(f"no exact symbol {symbol}")
    body = assembly.split(f"<{symbol}>:\n", 1)[1].split("\n\n", 1)[0]
    if not re.search(pattern, body):
        raise ValueError(f"missing {pattern} in {symbol}")
    return body


class Packed(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.work = Path(work.name)

    def invoke(self, *args):
        return subprocess.check_output(args, cwd=self.work, timeout=120, text=True,
                                       env=dict(os.environ, PRPL_NO_CACHE="1", UBSAN_OPTIONS="halt_on_error=1"))

    def compile_probe(self, *flags):
        self.invoke(CLI, "build", "--level", "2", "--emit-c", FIXTURE, "-o", "main.c")
        self.invoke("gcc", *flags, "-I.", PROBE, "-lm", "-pthread", "-o", "probe")
        output = self.invoke("./probe")
        self.assertIn("417 integer and 260 ordered floating cases", output)
        print(output, end="")

    def test_strided_dot(self):
        for engine in (["--vm"], [], ["--optimize"], ["--backend", "llvm"]):
            with self.subTest(engine=engine):
                self.assertEqual(self.invoke(CLI, "run", "--level", "2", *engine, FIXTURE), expected())

    def test_quantization(self):
        samples = [-1000.0, -127.0, -126.5001, -126.5, -126.4999, -1.5, -0.5, 0.0,
                   0.5, 1.5, 126.4999, 126.5, 127.0, 1000.0]
        codes = [min(127, max(-127, int(v + 127.0 + 0.5) - 127)) for v in samples]
        energy = sum(x * x for x in codes)
        answer = (f"{codes}\n{codes}\n{energy} {energy}\n"
                  "[-127, 0, 127]\n[-127, -127, 0, 127]\n[]\n")
        reference = Path("examples/vector_db/kernel/hnsw_sq8.prpl").read_text()
        scalar = reference[reference.index("export fn clamp("):reference.index("prove `clamp ")]
        comparison = self.work / "comparison.prpl"
        comparison.write_text(QUANTIZE.read_text() + "\n" + scalar.replace("export fn", "fn")
                              + "print(quantize_sq8(samples,-127.0,127.0) == codes)\n"
                              + "print(quantize_sq8(samples,-1.7,1.9) == num.quantize_sq8(packed,-1.7,1.9))\n")
        bad = self.work / "invalid.prpl"
        for engine in (["--vm"], [], ["--optimize"], ["--backend", "llvm"]):
            with self.subTest(engine=engine):
                for args, code in [("[0.5],1.0,1.0", "F009"), ("[0.5],-1e308,1e308", "F009"),
                                   ("[0.5],0.0,1e-310", "F009"), ("[true],0.0,1.0", "E005")]:
                    bad.write_text(f"use `std/array` as num\nprint(num.quantize_sq8({args}))\n")
                    result = subprocess.run([CLI, "run", *engine, bad], text=True, capture_output=True,
                                            cwd=self.work, timeout=90)
                    self.assertEqual((result.returncode, result.stdout), (3 if code == "E005" else 2, ""))
                    self.assertRegex(result.stderr, code + ".*line 2")
                self.assertEqual(self.invoke(CLI, "run", "--level", "2", *engine, comparison), answer + "true\ntrue\n")

    def test_sanitized(self):
        self.compile_probe("-O2", "-ffp-contract=fast", "-fno-omit-frame-pointer",
                           "-fsanitize=address,undefined", "-no-pie")

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux", "Linux x86-64")
    def test_signed_abi(self):
        source = PROBE.with_name("product_abi.c")
        self.invoke(CLI, "build", "--level", "2", "--emit-c", FIXTURE, "-o", "main.c")
        self.invoke("gcc", "-O1", "-fsanitize=address,undefined", "-fno-sanitize-recover=all",
                    "-no-pie", "-I.", source, "-lm", "-pthread", "-o", "checked")
        self.assertEqual(self.invoke("./checked"), "10 rejected layouts and a repaired product\n")
        self.invoke("gcc", "-O3", "-g", "-fomit-frame-pointer", "-fasynchronous-unwind-tables",
                    "-fno-inline", "-fno-ipa-cp", "-fno-optimize-sibling-calls", "-I.",
                    source, "-lm", "-pthread", "-o", "abi")
        trace = self.invoke("gdb", "-nx", "-batch", "-iex", "set debuginfod enabled off",
                            "-iex", "set auto-load off", "-iex", "set disable-randomization off",
                            "-x", source.with_name("product_frames.gdb"), "--args", "./abi")
        self.assertRegex(trace, r"verified pv_signed_(vnni|wide|avx2) -> pv_signed_product"
                                r" -> pv_packed_vector_dot -> main\n$")

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux", "Linux x86-64")
    def test_generic_musl(self):
        self.invoke(CLI, "build", "--level", "2", "--emit-c", FIXTURE, "-o", "main.c")
        self.invoke("zig", "cc", "-target", "x86_64-linux-musl", "-O3", "-UNDEBUG",
                    "-I.", PROBE, "-lm", "-pthread", "-o", "probe")
        self.assertIn("417 integer and 260 ordered floating cases", self.invoke("./probe"))

    def test_blocked_matmul(self):
        source = PROBE.with_name("matmul_time.c")
        recipe = FIXTURE.with_name("modules") / "array.prpl"
        self.invoke(CLI, "build", "--level", "2", "--emit-c", recipe, "-o", "main.c")
        self.invoke("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                    "-no-pie", "-I.", source, "-lm", "-pthread", "-o", "checked")
        self.invoke("./checked", "tails")
        self.invoke("gcc", "-O3", "-ffp-contract=off", "-I.", source, "-lm", "-pthread", "-o", "probe")
        samples = self.invoke("./probe").splitlines()
        self.assertEqual(len(samples), 50)
        for i, row in enumerate(samples):
            n, k, m, repetitions, pair, first, scalar, packed = row.split()
            self.assertEqual(int(pair), i % 10 + 1)
            self.assertIn(first, ("0", "1"))
            self.assertGreater(min(map(float, (n, k, m, repetitions, scalar, packed))), 0)
        print("\n".join(samples))

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux", "Linux x86-64")
    def test_simd_lesson(self):
        source = PROBE.with_name("simd_lesson.c")
        self.invoke(CLI, "build", "--level", "2", "--emit-c", FIXTURE, "-o", "main.c")
        flags = ["gcc", "-O3", "-Werror=stringop-overflow", "-fno-inline", "-fno-ipa-cp", "-fno-tree-vectorize", "-I.",
                 source, "-lm", "-pthread", "-o", "lesson"]
        self.invoke(*flags, "-DTRACE_CALLS", "-finstrument-functions")
        trace = self.invoke("./lesson")
        self.invoke(*flags)
        timing = self.invoke("./lesson")
        print(trace + timing, end="")
        assembly = self.invoke("objdump", "-d", "lesson")
        sizes = [15, 16, 17, 31, 32, 33, 63, 64, 65, 129]
        self.assertEqual(len(trace.splitlines()), len(sizes))
        for n, line in zip(sizes, trace.splitlines(), strict=True):
            tag, length, tier, width, tail, value = line.split()
            self.assertEqual((tag, int(length)), ("trace", n))
            self.assertIn(int(tier), [-1, 1, 2, 3])
            options = [(64, 3), (32, 2), (16, 1)]
            block = next((w for w, t in options if n >= w and int(tier) >= t), 0)
            self.assertEqual((int(width), int(tail)), (block, n % block if block else n))
            answer = sum((i + 1 - 125) * ((i + 3) % 19 - 9) for i in range(n))
            self.assertEqual(int(value), answer)
        for row, (n, mode) in zip(timing.splitlines(),
                                 [(n, m) for n in sizes for m in ("scalar", "dispatch")], strict=True):
            tag, length, label, ns = row.split()
            self.assertEqual((tag, int(length), label), ("time", n, mode))
            self.assertGreater(float(ns), 0)
        for name, opcode in [("vnni", "vpdpbusd"), ("wide", "vpmaddwd"), ("avx2", "vpmaddwd")]:
            body = instruction("pv_signed_" + name, assembly, opcode)
            self.assertIn("imul", body)
        self.assertNotRegex(instruction("scalar", assembly, "imul"), r"vpmaddwd|vpdpbusd")

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux", "Linux x86-64")
    def test_os_fallback(self):
        source = PROBE.with_name("product_os.c")
        self.invoke(CLI, "build", "--level", "2", "--emit-c", FIXTURE, "-o", "main.c")
        self.invoke("gcc", "-O3", "-fno-inline", "-fno-tree-vectorize", "-finstrument-functions",
                    "-I.", source, "-lm", "-pthread", "-o", "osprobe")
        for args in ([], ["missing-ymm-state"]):
            self.assertEqual(self.invoke("./osprobe", *args), "scalar fallback\n")
        self.compile_probe("-O3", "-fno-inline", "-fno-ipa-cp")

    @unittest.skipUnless(platform.machine() == "x86_64", "x86-64 kernel symbols")
    def test_instruction_boundaries(self):
        self.compile_probe("-O3", "-fno-inline", "-fno-ipa-cp")
        assembly = self.invoke("objdump", "-d", "probe")
        for symbol, opcode in [
            ("pv_signed_avx2", r"\bvpmaddwd\s+%ymm"),
            ("pv_signed_wide", r"\bvpmaddwd\s+%zmm"),
            ("pv_signed_vnni", r"\bvpdpbusd\s+[^\n]*%zmm"),
            ("pv_sq8_avx2", r"\bvcvttpd2dq\s+%ymm"),
            ("pv_add_eight", r"\bvmulpd\s+%zmm"),
        ]:
            with self.assertRaises(ValueError):
                instruction("pv_vector_level", assembly, opcode)
            body = instruction(symbol, assembly, opcode)
            if symbol == "pv_add_eight":
                self.assertNotRegex(body, "vfmadd")
                self.assertIn("vaddsd", body)
        for symbol in ("pv_signed_avx2", "pv_signed_wide", "pv_signed_vnni"):
            instruction("pv_signed_product", assembly, f"<{symbol}>")
        instruction("pv_packed_vector_dot", assembly, "<pv_signed_product>")


if __name__ == "__main__":
    unittest.main()
