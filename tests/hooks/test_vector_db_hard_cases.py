"""Vector DB hard-case tests across VM, C11, and LLVM (Tasks 8.5, 8.6, 8.7)."""
from pathlib import Path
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


def run_case(asset_rel, flags):
    src = asset_text(asset_rel)
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "main.prpl"
        path.write_text(src, encoding="utf-8")
        return subprocess.run(
            [str(CLI), "run", "--level", "2", *flags, str(path)],
            cwd=work,
            text=True,
            capture_output=True,
            timeout=90,
        )


def oracle_non_simd_dot(dim):
    a = [((i * 7 + 1) % 19) - 9 for i in range(dim)]
    b = [((i * 7 + 3) % 19) - 9 for i in range(dim)]
    return sum(x * y for x, y in zip(a, b, strict=True))


class VectorDbHardCases(unittest.TestCase):
    def test_zero_ties_nonfinite_and_i8_extremes(self):
        expected = "0.0 0.0 -2.0 -2.0\n0 1\n65536 64516 -65024\n"
        for flags in BACKENDS:
            with self.subTest(backend=flags):
                res = run_case("hooks/test_vector_db_hard_cases/hard_cases_core.prpl", flags)
                self.assertEqual(res.returncode, 0, res.stderr)
                self.assertEqual(res.stdout, expected)

    def test_non_simd_dims_sparse_dense_and_scale_shift(self):
        dim_lines = [f"{d} {oracle_non_simd_dot(d)}" for d in (7, 13, 65, 129)]
        sparse_dense = 120 * 6 + (-50) * 12
        expected = "\n".join(dim_lines) + f"\n{sparse_dense}\n127 127 25 127\n"
        for flags in BACKENDS:
            with self.subTest(backend=flags):
                res = run_case("hooks/test_vector_db_hard_cases/hard_cases_dims_shift.prpl", flags)
                self.assertEqual(res.returncode, 0, res.stderr)
                self.assertEqual(res.stdout, expected)

    def test_dimension_mismatch_fails_closed(self):
        for flags in BACKENDS:
            with self.subTest(backend=flags):
                res = run_case("hooks/test_vector_db_hard_cases/hard_cases_dim_mismatch.prpl", flags)
                self.assertEqual(res.returncode, 2, res.stdout + res.stderr)
                self.assertIn("E_DIM_MISMATCH", res.stderr)

    def test_delete_reinsert_and_adversarial_near_ties(self):
        expected = "4 2 3\n2 3 1\n5 2 3\n"
        for flags in BACKENDS:
            with self.subTest(backend=flags):
                res = run_case("hooks/test_vector_db_hard_cases/hard_cases_delete_neartie.prpl", flags)
                self.assertEqual(res.returncode, 0, res.stderr)
                self.assertEqual(res.stdout, expected)


if __name__ == "__main__":
    unittest.main()
