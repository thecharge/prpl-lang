"""Verify per-package incremental mutation receipt caching."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import mutation_unit_cache as cache  # noqa: E402


class MutationUnitCacheTests(unittest.TestCase):
    def test_store_reuse_invalidation_and_tamper(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
            base = Path(tmp)
            src = base / "mutants.out"
            src.mkdir()
            (src / "mutants.json").write_text("[]", encoding="utf-8")
            extra = base / "dep.rs"
            extra.write_text("fn a() {}", encoding="utf-8")
            pkg = "prpl-constants"
            tools = {"rustc": "1.88.0"}
            key1 = cache.package_key(pkg, ["m1", "m2"], tools, "pol1", [str(extra)])
            cache.store_package(pkg, key1, src, 2)

            out = base / "reused"
            rec = cache.try_reuse_package(pkg, key1, out)
            self.assertIsNotNone(rec)
            self.assertEqual(rec["count"], 2)
            self.assertTrue((out / "mutants.json").is_file())

            # Changing a dependency input invalidates key.
            extra.write_text("fn a() { 1 }", encoding="utf-8")
            key2 = cache.package_key(pkg, ["m1", "m2"], tools, "pol1", [str(extra)])
            self.assertNotEqual(key1, key2)
            self.assertIsNone(cache.try_reuse_package(pkg, key2, out))

            # Tampered receipt is rejected.
            receipt = cache.package_cache_dir(pkg, key1) / "verified.json"
            data = json.loads(receipt.read_text())
            data["payload"]["count"] = 999
            receipt.write_text(json.dumps(data))
            self.assertIsNone(cache.try_reuse_package(pkg, key1, out))


if __name__ == "__main__":
    unittest.main()
