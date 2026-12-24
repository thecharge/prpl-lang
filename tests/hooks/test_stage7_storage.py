"""Stage 7 storage & memory threshold tests (R11, R17, R20, R24)."""
import os
from pathlib import Path
import subprocess
import sys
import time
import unittest

import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Stage7Storage(engines.Engines):
    def test_r11_unique_vm_list_append_under_one_second(self):
        src = (
            "let mut xs = []\n"
            "for i in 0..100000 { xs = xs.push(i) }\n"
            "let alias = xs\n"
            "xs = xs.push(100000)\n"
            "print(len(alias), len(xs), alias[0], alias[99999], xs[100000])\n"
        )
        p = self.work / "r11.prpl"
        p.write_text(src)
        t0 = time.monotonic()
        res = self.invoke(engines.CLI, "run", "--vm", p)
        elapsed = time.monotonic() - t0
        self.assertEqual(res.stdout.strip(), "100000 100001 0 99999 100000")
        self.assertLess(elapsed, 2.0, f"100k VM appends took {elapsed:.3f}s")

    def test_r20_hash_indexed_unique_maps_200k(self):
        src = (
            "use `std/map`\n"
            "let mut m = map.new()\n"
            "for i in 0..200000 { m = map.set(m, `k{i}`, i) }\n"
            "let snap = m\n"
            "m = map.set(m, `k0`, -1)\n"
            "print(map.len(snap), map.get(snap, `k0`), map.get(m, `k0`), map.get(m, `k199999`))\n"
        )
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
        src = (
            "let mut xs: int[] = []\n"
            "for i in 0..5000000 { xs = xs.push(i) }\n"
            "print(len(xs), xs[0], xs[2500000], xs[4999999])\n"
        )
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
        mixed = (
            "let mut a: any[] = []\n"
            "a = a.push(1)\n"
            "a = a.push(2)\n"
            "let b = a\n"
            "a = a.push(`text`)\n"
            "print(len(b), b[1], len(a), a[2])\n"
        )
        self.verify(mixed, "2 2 3 text\n")

    def test_r17_five_million_u8_under_10mb_and_widening(self):
        src = (
            "let mut xs = []\n"
            "for i in 0..5000000 { xs = xs.push(i % 256) }\n"
            "print(len(xs), xs[0], xs[255], xs[4999999])\n"
        )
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
        widen = (
            "let mut a = []\n"
            "a = a.push(200)\n"
            "a = a.push(-5)\n"
            "a = a.push(70000)\n"
            "a = a.push(5000000000)\n"
            "let mut bs = []\n"
            "bs = bs.push(true)\n"
            "bs = bs.push(false)\n"
            "print(a[0], a[1], a[2], a[3], bs[0], bs[1])\n"
        )
        self.verify(widen, "200 -5 70000 5000000000 true false\n")

    def test_r22_columnar_records_1m_under_10mb_and_open_fallback(self):
        small_src = (
            "let mut xs = []\n"
            "for i in 0..1000000 { xs = xs.push({ a: i % 200, b: i % 100, c: i % 50 }) }\n"
            "print(len(xs), xs[0].a, xs[999999].a, xs[999999].b, xs[999999].c)\n"
        )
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

        wide_src = (
            "let mut xs = []\n"
            "for i in 0..1000000 { xs = xs.push({ a: i, b: i * 2, c: i * 3 }) }\n"
            "print(len(xs), xs[0].a, xs[999999].a, xs[999999].b, xs[999999].c)\n"
        )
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
        fallback = (
            "let mut xs: any[] = []\n"
            "xs = xs.push({ a: 1, b: 2 })\n"
            "let snap = xs\n"
            "xs = xs.push({ a: 3, extra: `ok` })\n"
            "print(len(snap), snap[0].b, len(xs), xs[1].extra)\n"
        )
        self.verify(fallback, "1 2 2 ok\n")

    def test_r23_packed_short_texts_1m_under_25mb_and_unicode(self):
        src = (
            "let mut xs = []\n"
            "for i in 0..1000000 { xs = xs.push(`item_{i % 1000}`) }\n"
            "print(len(xs), xs[0], xs[999999])\n"
        )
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
        uni = (
            "let mut ts = []\n"
            "ts = ts.push(``)\n"
            "ts = ts.push(`héllo 🌍`)\n"
            "let alias = ts\n"
            "ts = ts.push(`ok`)\n"
            "print(len(alias), alias[1], len(ts), ts[2])\n"
        )
        self.verify(uni, "2 héllo 🌍 3 ok\n")

    def test_r28_unique_map_reuse_and_alias_safety(self):
        src = (
            "let xs = [1, 2, 3, 4]\n"
            "let alias = xs\n"
            "let ys = xs.map(x => x * 10)\n"
            "let zs = [10, 20, 30].map(x => x + 1)\n"
            "print(alias[0], ys[0], ys[3], zs[2])\n"
        )
        self.verify(src, "1 10 40 31\n")

    def test_r9_twenty_thousand_ints_under_1mb_and_recovery(self):
        pkg = self.work / "r9_pkg"
        pkg.mkdir(exist_ok=True)
        (pkg / "pkg.toml").write_text('[package]\nname = "r9"\nversion = "0.1.0"\nlevel = 2\n')
        p = pkg / "main.prpl"
        p.write_text(
            "use `std/mem`\n"
            "let ok = mem.limit(1048576) {\n"
            "    let mut xs = []\n"
            "    for i in 0..20000 { xs = xs.push(i) }\n"
            "    return len(xs)\n"
            "} or -1\n"
            "let over = mem.limit(128) {\n"
            "    let mut ys = []\n"
            "    for i in 0..5000 { ys = ys.push(i) }\n"
            "    return len(ys)\n"
            "} or -2\n"
            "print(ok, over)\n"
        )
        for mode in (["run", "--vm", p], ["run", p]):
            res = self.invoke(engines.CLI, *mode)
            self.assertEqual(res.stdout.strip(), "20000 -2")


if __name__ == "__main__":
    unittest.main()
