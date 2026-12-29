"""Compile typed PRPL wrappers and exercise both normal and optimized native calls."""
import ctypes as c
import math
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language/math/scalar.txt")
ROWS = [line.split() for line in FIXTURES.read_text().splitlines()]


def identifier(name, width):
    return name + ("_f32" if width == "32" else "")


def wrapper(name, arity):
    base = name.removesuffix("_f32")
    args = list("xyz"[:arity])
    params = ", ".join(f"{key}: {'int' if base == 'ldexp' and key == 'y' else 'float'}" for key in args)
    call = f"math.{name}({', '.join(args)})"
    expression = call + ".fraction" if base == "frexp" else call
    yield f"export fn sample_{name}({params}): float {{ return {expression} }}"
    if base == "frexp":
        yield f"export fn exponent_{name}({params}): int {{ return {call}.exponent }}"


def decode(raw):
    return struct.unpack(">f" if len(raw) == 8 else ">d", bytes.fromhex(raw))[0]


def check(library, row):
    name, width, distance, expected_bits, power, *inputs = row
    method = identifier(name, width)
    fn = getattr(library, "sample_" + method)
    args = [decode(x) for x in inputs]
    types = [c.c_double] * len(args)
    if name == "ldexp":
        types[1] = c.c_int64
        args[1] = int(args[1])
    fn.argtypes = types
    fn.restype = c.c_double
    value = fn(*args)
    expected = decode(expected_bits)
    if name == "frexp":
        exp = getattr(library, "exponent_" + method)
        exp.argtypes = types
        exp.restype = c.c_int64
        if exp(*args) != int(power):
            return False
    if math.isnan(expected):
        return math.isnan(value)
    encoded = struct.pack(">f" if width == "32" else ">d", value).hex()
    if not math.isfinite(value) or not math.isfinite(expected) or not value or not expected:
        return encoded == expected_bits
    return (decode(encoded) == value and
            abs(int(encoded, 16) - int(expected_bits, 16)) <= int(distance))


class Scalar(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_native(self):
        functions = {identifier(r[0], r[1]): len(r) - 5 for r in ROWS}
        self.assertEqual(len(functions), 76)
        source = self.root / "all.prpl"
        lines = ["use `std/math`"]
        for name, arity in functions.items():
            lines.extend(wrapper(name, arity))
        source.write_text("\n".join(lines) + "\n")
        for mode, flags in [("default", []), ("optimized", ["--optimize"])]:
            with self.subTest(mode=mode):
                output = self.root / f"lib{mode}.so"
                subprocess.run([CLI, "build", "--level", "2", "--shared", *flags, source,
                                "-o", output], check=True, timeout=120)
                lib = c.CDLL(str(output))
                mismatches = [row for row in ROWS if not check(lib, row)]
                self.assertEqual(mismatches, [], str(mismatches[:10]))

    def test_errors(self):
        for expression, code in [("sin(1.0<m>)", "E012"), ("sqrt(decimal(9))", "E005"),
                                 ("sqrt(1.0, 2.0)", "E005"), ("sqrt(`a`)", "E005"),
                                 ("ldexp(0.75, 2.5)", "E009")]:
            with self.subTest(expression=expression):
                path = self.root / "bad.prpl"
                path.write_text(f"use `std/math`\nprint(math.{expression})\n")
                result = subprocess.run([CLI, "check", path], capture_output=True, text=True, timeout=15)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(code, result.stderr)
        path = self.root / "ok.prpl"
        path.write_text(asset_text("hooks/test_scalar_math/errors_ok.prpl"))
        for flags in (["--vm"], [], ["--optimize"], ["--backend", "llvm"]):
            result = subprocess.check_output([CLI, "run", *flags, path], text=True, timeout=60)
            self.assertEqual(result, "0.0\n3.0\n")

    def test_device(self):
        source = self.root / "hosted.prpl"
        source.write_text("use `std/fs`\nprint(fs.exists(`a`))\n")
        for chip in ("esp32c3", "esp32c6", "ch32v003", "ch32v307", "stm32f4", "stm32h7", "rp2040"):
            output = self.root / f"{chip}.o"
            result = subprocess.run([CLI, "build", "--mcu", chip, source, "-o", output],
                                    text=True, capture_output=True, timeout=30)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("E015", result.stderr)
            self.assertIn("std/fs", result.stderr)
            self.assertFalse(output.exists())
        math_src = self.root / "mcu_math.prpl"
        math_src.write_text("use `std/math`\nlet x = math.sqrt_f32(9.0)\n")
        check_res = subprocess.run([CLI, "check", "--mcu", "stm32f4", math_src],
                                   text=True, capture_output=True, timeout=15)
        self.assertEqual(check_res.returncode, 0, check_res.stderr)
        gpu_template = asset_text("hooks/test_scalar_math/gpu_template.prpl")
        for method in ["not_real", "sqrt", "sqrt_f32"]:
            path = self.root / "gpu.prpl"
            path.write_text(gpu_template.replace("__METHOD__", method))
            result = subprocess.run([CLI, "check", "--level", "3", path], text=True,
                                    capture_output=True, timeout=15)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("E022", result.stderr)
            self.assertIn(f"math.{method}", result.stderr)

    def test_exact_decimal(self):
        source = self.root / "decimal.prpl"
        for expression in ["parse(1.25)", "add(1.25, `2`)", "mul(`1`, 1.25)",
                           "sub(1.25, `1`)", "cmp(1.25, `1`)", "div(`1`, `2`, 1.25)",
                           "round(`1`, 1.25)", "from_int(1.25)", "to_float(1.25)"]:
            with self.subTest(expression=expression):
                source.write_text(f"use `std/decimal`\nprint(decimal.{expression})\n")
                result = subprocess.run([CLI, "check", source], capture_output=True, text=True, timeout=15)
                self.assertNotEqual(result.returncode, 0)
                self.assertRegex(result.stderr, "E00[59]")
        source.write_text(asset_text("hooks/test_scalar_math/exact_decimal.prpl"))
        for flags in (["--vm"], [], ["--optimize"]):
            output = subprocess.check_output([CLI, "run", *flags, source], text=True, timeout=60)
            self.assertEqual(output, "9007199254740993 9007199254740992.0\n")

    def test_separate_rounding(self):
        path = self.root / "fused.prpl"
        lines = ["use `std/math`"]
        for shift, suffix in [(13, "_f32"), (27, "")]:
            delta = 2.0 ** -shift
            left, right = 1.0 + delta, 1.0 - delta
            lines.append(f"let product{shift} = math.abs{suffix}({left} * {right})")
            lines.append(f"print(product{shift} - 1.0, math.fma{suffix}({left}, {right}, -1.0) < 0.0)")
        path.write_text("\n".join(lines) + "\n")
        for flags in (["--vm"], [], ["--optimize"], ["--backend", "llvm"]):
            output = subprocess.check_output([CLI, "run", *flags, path], text=True, timeout=60)
            self.assertEqual(output, "0.0 true\n" * 2)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux ELF audit")
    def test_single_operation(self):
        source, unit, binary = (self.root / name for name in ("one.prpl", "one.c", "one"))
        source.write_text("use `std/math`\nfn main(args: text[]) { print(math.sqrt(float(len(args)))) }\n")
        for flag, artifact in [("--emit-c", unit), ("--optimize", binary)]:
            subprocess.run([CLI, "build", flag, source, "-o", artifact], check=True, timeout=90)
        self.assertEqual(subprocess.check_output([binary, *"abcd"], text=True), "2.0\n")
        self.assertIn("sqrt(pv_as_quantity(", unit.read_text())
        # Inspect a second unstripped link so stripped symbols cannot hide unused code.
        debug = self.root / "symbols"
        subprocess.run(["cc", "-O2", "-ffunction-sections", "-fdata-sections", unit,
                        "-Wl,--gc-sections", "-lm", "-o", debug], check=True, timeout=90)
        symbols = subprocess.check_output(["nm", debug], text=True)
        self.assertRegex(symbols, r"\bsqrt\b")
        self.assertNotRegex(symbols, r"\b(sin|cos|log|pow|tgamma|lgamma|frexp|erfc)f?\b")
        deps = subprocess.check_output(["readelf", "-d", binary], text=True, env={**os.environ, "LC_ALL": "C"})
        self.assertNotIn("NEEDED", deps)
        print(f"One dynamic input, static executable of {binary.stat().st_size} bytes")


if __name__ == "__main__":
    unittest.main()
