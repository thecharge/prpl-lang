"""IEEE-754 bit-pattern oracle differential tests across VM, C11, and LLVM (Task 3.8)."""
import math
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
BACKENDS = (("--vm",), (), ("--backend", "llvm"))


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


def f64_bits(value):
    return struct.unpack(">Q", struct.pack(">d", value))[0]


def run_prpl(source, flags):
    with tempfile.TemporaryDirectory() as work:
        src = Path(work) / "main.prpl"
        src.write_text(source, encoding="utf-8")
        return subprocess.run(
            [str(CLI), "run", "--level", "2", *flags, str(src)],
            cwd=work,
            text=True,
            capture_output=True,
            timeout=90,
        )


class Ieee754OracleTests(unittest.TestCase):
    def test_ieee754_bit_pattern_parity(self):
        src = asset_text("hooks/test_ieee754_oracle/ieee754_edge_cases.prpl")
        outputs = {}
        for flags in BACKENDS:
            res = run_prpl(src, flags)
            self.assertEqual(res.returncode, 0, f"{flags}: {res.stderr}")
            self.assertEqual(res.stderr, "")
            outputs[flags] = res.stdout

        vm_out = outputs[("--vm",)]
        for flags in BACKENDS[1:]:
            self.assertEqual(outputs[flags], vm_out, f"divergence on {flags}")

        lines = vm_out.strip().splitlines()
        self.assertEqual(len(lines), 7)

        # Signed zero distinction via atan2(+-0.0, -1.0) -> +-pi
        atan_pos, atan_neg = (float(tok) for tok in lines[1].split())
        self.assertEqual(f64_bits(atan_pos), f64_bits(math.atan2(0.0, -1.0)))
        self.assertEqual(f64_bits(atan_neg), f64_bits(math.atan2(-0.0, -1.0)))
        self.assertNotEqual(f64_bits(atan_pos), f64_bits(atan_neg))

        # +Inf, -Inf, NaN bit patterns & predicates
        pinf, ninf, nanv, is_nan, pfin, nfin = lines[2].split()
        self.assertEqual(f64_bits(float(pinf)), 0x7FF0_0000_0000_0000)
        self.assertEqual(f64_bits(float(ninf)), 0xFFF0_0000_0000_0000)
        self.assertEqual(nanv, "NaN")
        self.assertEqual((is_nan, pfin, nfin), ("true", "false", "false"))

        # Subnormal bit patterns: 5e-324 (0x1), max subnormal (0x000F_FFFF_FFFF_FFFF), min normal (0x0010_0000_0000_0000)
        sub_min, sub_max, min_norm = (float(tok) for tok in lines[3].split())
        self.assertEqual(f64_bits(sub_min), 0x0000_0000_0000_0001)
        self.assertEqual(f64_bits(sub_max), f64_bits(2.225073858507201e-308))
        self.assertEqual(f64_bits(min_norm), 0x0010_0000_0000_0000)
        self.assertEqual(lines[4], "true true true")

        # Rounding, floor, ceil
        self.assertEqual(lines[5], "1 2 3 -1 -2 -3")
        self.assertEqual(lines[6], "0 1 -1 0")


if __name__ == "__main__":
    unittest.main()
