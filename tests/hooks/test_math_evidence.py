"""Incomplete runs, substituted targets and changed inputs cannot qualify a cell."""
from copy import deepcopy
import json
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts"))
import math_evidence as evidence
import math_results as pages


class Coverage(unittest.TestCase):
    def setUp(self):
        self.report = json.loads((ROOT/evidence.RESULT).read_bytes())

    def test_cells(self):
        expected = pages.verified(ROOT)
        self.assertEqual(len(expected), 76)
        self.assertEqual(sum(expected.values()), 816)
        for target in evidence.TARGETS:
            with self.subTest(target=target):
                bad = deepcopy(self.report)
                bad["cells"][target]["math.sqrt"] -= 1
                with self.assertRaisesRegex(ValueError, "Unverified"):
                    pages.validate(ROOT,bad)
                bad["cells"]["CUDA"] = bad["cells"].pop(target)
                with self.assertRaisesRegex(ValueError, "provider"):
                    pages.validate(ROOT,bad)
        self.assertEqual(pages.validate(ROOT,self.report), expected)

    def test_inputs(self):
        for path in evidence.FILES:
            changed = deepcopy(self.report)
            changed["data"][path] = "0"*64
            with self.assertRaisesRegex(ValueError, "Stale"):
                pages.validate(ROOT,changed)
        self.assertIn("76",pages.section(ROOT))

    def test_device_evidence(self):
        for field, bad in (("adapter", ["google", "unknown"]), ("precision", "binary64"),
                           ("fallback", False), ("chromium", "unknown"), ("methods", [])):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "WebGPU"):
                copy = deepcopy(self.report)
                copy["webgpu"][field] = bad
                pages.validate(ROOT, copy)
        for field in ("count", "frozen"):
            copy = deepcopy(self.report)
            copy["webgpu"]["methods"][0][field] -= 1
            with self.assertRaisesRegex(ValueError, "WebGPU"):
                pages.validate(ROOT, copy)

    def test_logs(self):
        lines = [f"{name} passed 816 binary32/64 scalar cases." for name in evidence.TARGETS[:-1]]
        lines.append("Chromium 156.0.8078.47 passed 816 binary32/64 scalar cases on the WASM VM.")
        counts = evidence.counts(ROOT)
        for i in range(len(lines)):
            with self.assertRaises(ValueError):
                evidence.results("\n".join(lines[:i]+lines[i+1:]),counts)
        with self.assertRaises(ValueError):
            evidence.results("\n".join(lines).replace("816","815"),counts)
        self.assertEqual(evidence.results("\n".join(lines),counts)["cells"],self.report["cells"])


if __name__ == "__main__":
    unittest.main()
