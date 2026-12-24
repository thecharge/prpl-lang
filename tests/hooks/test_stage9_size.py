"""Stage 9 binary size and Unicode case table tests (R29, R30)."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import unittest

import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Stage9Size(engines.Engines):
    def test_r29_compact_unicode_case_table_and_parity(self):
        parity_src = "print(`straße`.upper(), `ΌΣΟΣ`.lower(), `Σ`.lower(), `ﬁ`.upper(), `İ`.lower())\n"
        self.verify(parity_src, "STRASSE όσος σ FI i̇\n")

        one_line = self.work / "upper.prpl"
        one_line.write_text("print(`straße`.upper())\n")
        if shutil.which("gcc"):
            c_out = self.work / "upper.c"
            self.invoke(engines.CLI, "build", "--emit-c", one_line, "-o", c_out)
            bin_out = self.work / "upper_gcc"
            subprocess.run(
                [
                    "gcc", "-std=c11", "-Os", "-g0",
                    "-fno-asynchronous-unwind-tables", "-fno-unwind-tables",
                    "-ffunction-sections", "-fdata-sections",
                    "-Wl,--gc-sections", "-Wl,-s",
                    str(c_out), "-lm", "-pthread", "-ldl", "-o", str(bin_out),
                ],
                check=True,
            )
            res = subprocess.run([str(bin_out)], capture_output=True, text=True, check=True)
            self.assertEqual(res.stdout.strip(), "STRASSE")
            self.assertLess(bin_out.stat().st_size, 60 * 1024)

    def test_r30_opt_in_small_binary_build(self):
        grep_src = engines.ROOT / "benchmarks/grep_rg/prpl_grep.prpl"
        def_bin = self.work / "grep_default"
        small_bin = self.work / "grep_small"
        self.invoke(engines.CLI, "build", "--level", "3", grep_src, "-o", def_bin)
        self.invoke(engines.CLI, "build", "--level", "3", "--small", grep_src, "-o", small_bin)
        sd, ss = def_bin.stat().st_size, small_bin.stat().st_size
        reduction = (sd - ss) / sd
        self.assertGreaterEqual(reduction, 0.10, f"default={sd}, small={ss}, reduction={reduction:.3f}")


if __name__ == "__main__":
    unittest.main()
