"""Seeded Python-oracle differential tests for 64..512-bit signed/unsigned integers (Tasks 3.5-3.7)."""
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
BACKENDS = (("--vm",), (), ("--backend", "llvm"))
TYPES = (
    ("u64", 64, False),
    ("i128", 128, True),
    ("u128", 128, False),
    ("i256", 256, True),
    ("u256", 256, False),
    ("i512", 512, True),
    ("u512", 512, False),
)


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


def wrap_signed(value, width, signed):
    mask = (1 << width) - 1
    bits = value & mask
    if signed and bits >= (1 << (width - 1)):
        return bits - (1 << width)
    return bits


def trunc_div_rem(a, b):
    q = abs(a) // abs(b)
    if (a < 0) != (b < 0):
        q = -q
    return q, a - q * b


def oracle_outputs(a, b, sh, width, signed):
    q, r = trunc_div_rem(a, b)
    return [
        str(a + b),
        str(a - b),
        str(a * b),
        str(q),
        str(r),
        str(wrap_signed(a ^ b, width, signed)),
        str(wrap_signed(a & b, width, signed)),
        str(wrap_signed(a | b, width, signed)),
        str(wrap_signed(a << sh, width, signed)),
        str(a >> sh),
    ]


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


def pick_safe_operands(rng, width, signed):
    half = width // 3
    if signed:
        lo, hi = -(1 << half), (1 << half) - 1
        a = rng.randint(lo, hi)
        b = rng.randint(lo, hi)
    else:
        hi = (1 << half) - 1
        a = rng.randint(0, hi)
        b = rng.randint(1, hi)
    if b == 0:
        b = 1
    if not signed and a < b:
        a, b = b, a
    sh = rng.randint(0, width - 1)
    return a, b, sh


class WideIntOracleTests(unittest.TestCase):
    def test_seeded_randomized_wide_arithmetic(self):
        tmpl = asset_text("hooks/test_wide_int_oracle/wide_arith_template.prpl")
        rng = random.Random(20260808)
        for name, width, signed in TYPES:
            for trial in range(2):
                a, b, sh = pick_safe_operands(rng, width, signed)
                src = (
                    tmpl.replace("__TYPE__", name)
                    .replace("__A__", str(a))
                    .replace("__B__", str(b))
                    .replace("__SHIFT__", str(sh))
                )
                expected = "\n".join(oracle_outputs(a, b, sh, width, signed)) + "\n"
                for flags in BACKENDS:
                    with self.subTest(type=name, trial=trial, backend=flags):
                        res = run_prpl(src, flags)
                        self.assertEqual(res.returncode, 0, res.stderr)
                        self.assertEqual(res.stdout, expected)

    def test_wrapping_saturating_checked_and_width_transitions(self):
        src = asset_text("hooks/test_wide_int_oracle/wrapping_saturating_checked.prpl")
        expected = (
            "-9223372036854775808 9223372036854775807 -2\n"
            "18446744073709551615 30 0 30\n"
            "18446744073709551658 1311768467463790320 1311768467463790320 "
            "1311768467463790320 1311768467463790320 1311768467463790320\n"
        )
        for flags in BACKENDS:
            with self.subTest(backend=flags):
                res = run_prpl(src, flags)
                self.assertEqual(res.returncode, 0, res.stderr)
                self.assertEqual(res.stdout, expected)

    def test_overflow_by_one_faults_f002(self):
        tmpl = asset_text("hooks/test_wide_int_oracle/overflow_by_one_template.prpl")
        cases = [
            ("u64", str((1 << 64) - 1), "+"),
            ("u128", str((1 << 128) - 1), "+"),
            ("u256", str((1 << 256) - 1), "+"),
            ("u512", str((1 << 512) - 1), "+"),
            ("i512", str(-(1 << 511)), "-"),
        ]
        for name, val, op in cases:
            src = tmpl.replace("__TYPE__", name).replace("__VAL__", val).replace("__OP__", op)
            for flags in BACKENDS:
                with self.subTest(type=name, op=op, backend=flags):
                    res = run_prpl(src, flags)
                    self.assertEqual(res.returncode, 2, res.stdout + res.stderr)
                    self.assertIn("F002", res.stderr)

    def test_byte_order_roundtrip(self):
        src = asset_text("hooks/test_wide_int_oracle/byte_order_roundtrip.prpl")
        v512 = int(
            "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20"
            "2122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f40",
            16,
        )
        expected = f"true\ntrue\ntrue\ntrue\n{v512}\n"
        for flags in BACKENDS:
            with self.subTest(backend=flags):
                res = run_prpl(src, flags)
                self.assertEqual(res.returncode, 0, res.stderr)
                self.assertEqual(res.stdout, expected)


if __name__ == "__main__":
    unittest.main()
