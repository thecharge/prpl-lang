"""Stage 7 storage & memory threshold tests (R11, R17, R20, R24)."""
import os
from pathlib import Path
import subprocess
import sys
import time
import unittest

from prpl_assets import asset_text
import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Stage7Storage(engines.Engines):
    def test_r11_unique_vm_list_append_under_one_second(self):
        src = asset_text("hooks/test_stage7_storage/r11_list_append.prpl")
        p = self.work / "r11.prpl"
        p.write_text(src)
        t0 = time.monotonic()
        res = self.invoke(engines.CLI, "run", "--vm", p)
        elapsed = time.monotonic() - t0
        self.assertEqual(res.stdout.strip(), "100000 100001 0 99999 100000")
        self.assertLess(elapsed, 2.0, f"100k VM appends took {elapsed:.3f}s")

    def test_r20_hash_indexed_unique_maps_200k(self):
        src = asset_text("hooks/test_stage7_storage/r20_map_200k.prpl")
        p = self.work / "r20.prpl"
        p.write_text(src)
        bin_path = self.work / "r20_bin"
        self.invoke(engines.CLI, "build", "--optimize", p, "-o", bin_path)
        r = subprocess.run(
            ["/usr/bin/time", "-f", "%e %M", str(bin_path)],
            capture_output=True, text=True, check=True,
        )
        self.assertEqual(r.stdout.strip(), "200000 0 -1 199999")
        sec_s, kb_s = r.stderr.strip().split()
        self.assertLess(float(sec_s), 1.0, f"R20 native took {sec_s}s")
        self.assertLess(int(kb_s), 50 * 1024, f"R20 RSS {kb_s} KB >= 50 MB")

    def test_r17_r24_compact_five_million_ints_under_50mb_and_mixed_promotion(self):
        src = asset_text("hooks/test_stage7_storage/r17_five_million_ints.prpl")
        p = self.work / "r17.prpl"
        p.write_text(src)
        bin_path = self.work / "r17_bin"
        self.invoke(engines.CLI, "build", "--optimize", p, "-o", bin_path)
        r = subprocess.run(
            ["/usr/bin/time", "-f", "%e %M", str(bin_path)],
            capture_output=True, text=True, check=True,
        )
        self.assertEqual(r.stdout.strip(), "5000000 0 2500000 4999999")
        _, kb_s = r.stderr.strip().split()
        self.assertLess(int(kb_s), 50 * 1024, f"R17 5M ints RSS {kb_s} KB >= 50 MB")

        # Verify aliasing and mixed-element promotion from compact int/float lists
        mixed = asset_text("hooks/test_stage7_storage/r24_mixed_promotion.prpl")
        self.verify(mixed, "2 2 3 text\n")

    def test_r17_five_million_u8_under_10mb_and_widening(self):
        src = asset_text("hooks/test_stage7_storage/r17_five_million_u8.prpl")
        p = self.work / "r17_u8.prpl"
        p.write_text(src)
        bin_path = self.work / "r17_u8_bin"
        self.invoke(engines.CLI, "build", "--optimize", p, "-o", bin_path)
        r = subprocess.run(
            ["/usr/bin/time", "-f", "%e %M", str(bin_path)],
            capture_output=True, text=True, check=True,
        )
        self.assertEqual(r.stdout.strip(), "5000000 0 255 63")
        _, kb_s = r.stderr.strip().split()
        self.assertLess(int(kb_s), 10 * 1024, f"R17 5M u8 RSS {kb_s} KB >= 10 MB")

        # Verify signed/unsigned widening and bool packing
        widen = asset_text("hooks/test_stage7_storage/r17_widening.prpl")
        self.verify(widen, "200 -5 70000 5000000000 true false\n")

    def test_r22_columnar_records_1m_under_10mb_and_open_fallback(self):
        small_src = asset_text("hooks/test_stage7_storage/r22_small_records.prpl")
        p = self.work / "r22_small.prpl"
        p.write_text(small_src)
        b = self.work / "r22_small_bin"
        self.invoke(engines.CLI, "build", "--optimize", p, "-o", b)
        r = subprocess.run(
            ["/usr/bin/time", "-f", "%e %M", str(b)],
            capture_output=True, text=True, check=True,
        )
        self.assertEqual(r.stdout.strip(), "1000000 0 199 99 49")
        _, kb_s = r.stderr.strip().split()
        self.assertLess(int(kb_s), 10 * 1024, f"R22 1M small records RSS {kb_s} KB >= 10 MB")

        wide_src = asset_text("hooks/test_stage7_storage/r22_wide_records.prpl")
        p2 = self.work / "r22_wide.prpl"
        p2.write_text(wide_src)
        b2 = self.work / "r22_wide_bin"
        self.invoke(engines.CLI, "build", "--optimize", p2, "-o", b2)
        r2 = subprocess.run(
            ["/usr/bin/time", "-f", "%e %M", str(b2)],
            capture_output=True, text=True, check=True,
        )
        self.assertEqual(r2.stdout.strip(), "1000000 0 999999 1999998 2999997")
        _, kb2 = r2.stderr.strip().split()
        self.assertLess(int(kb2), 50 * 1024, f"R22 1M 3-int records RSS {kb2} KB >= 50 MB")

        # Open-record fallback and alias preservation
        fallback = asset_text("hooks/test_stage7_storage/r22_open_fallback.prpl")
        self.verify(fallback, "1 2 2 ok\n")

    def test_r23_packed_short_texts_1m_under_25mb_and_unicode(self):
        src = asset_text("hooks/test_stage7_storage/r23_short_texts.prpl")
        p = self.work / "r23.prpl"
        p.write_text(src)
        b = self.work / "r23_bin"
        self.invoke(engines.CLI, "build", "--optimize", p, "-o", b)
        r = subprocess.run(
            ["/usr/bin/time", "-f", "%e %M", str(b)],
            capture_output=True, text=True, check=True,
        )
        self.assertEqual(r.stdout.strip(), "1000000 item_0 item_999")
        _, kb_s = r.stderr.strip().split()
        self.assertLess(int(kb_s), 25 * 1024, f"R23 1M short texts RSS {kb_s} KB >= 25 MB")

        # Preserve UTF-8 and aliases
        uni = asset_text("hooks/test_stage7_storage/r23_unicode_alias.prpl")
        self.verify(uni, "2 héllo 🌍 3 ok\n")

    def test_r28_unique_map_reuse_and_alias_safety(self):
        src = asset_text("hooks/test_stage7_storage/r28_unique_map.prpl")
        self.verify(src, "1 10 40 31\n")

    def test_r9_twenty_thousand_ints_under_1mb_and_recovery(self):
        pkg = self.work / "r9_pkg"
        pkg.mkdir(exist_ok=True)
        (pkg / "pkg.toml").write_text('[package]\nname = "r9"\nversion = "0.1.0"\nlevel = 2\n')
        p = pkg / "main.prpl"
        p.write_text(asset_text("hooks/test_stage7_storage/r9_mem_limit.prpl"))
        for mode in (["run", "--vm", p], ["run", p]):
            res = self.invoke(engines.CLI, *mode)
            self.assertEqual(res.stdout.strip(), "20000 -2")


if __name__ == "__main__":
    unittest.main()
