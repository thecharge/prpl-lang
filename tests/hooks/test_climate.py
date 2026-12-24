"""Independent checks for generated roles, packed channels and sampled motion."""

import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import design_tokens as design

CLI = Path(sys.argv.pop(1)).resolve()
SOURCE = ROOT / design.PACKAGE / "main.prpl"


class ClimateTests(unittest.TestCase):
    def test_receipt_link(self):
        from build_pages import check_links

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "index.html").write_text(
                '<a href="benchmarks.html?suite=design_tokens_tui">Time</a>'
                '<a href="missing.html?suite=x#test">Missing</a>'
            )
            (root / "benchmarks.html").write_text("Measurements")
            self.assertEqual(check_links(root), ["index.html -> missing.html?suite=x#test"])

    def test_tokens(self):
        subprocess.run([sys.executable, "-B", "scripts/design_tokens.py"], check=True, cwd=ROOT)
        tokens, _ = design.inputs(ROOT)
        role = tokens["role"]["accent"]["dark"]
        original = role["$value"]
        for invalid in ("{role.invalid}", "{role.accent.dark}", "{color.accent}"):
            role["$value"] = invalid
            with self.assertRaises(ValueError):
                design.generated(tokens)
        role["$value"] = original
        self.assertIn(design.generated(tokens), SOURCE.read_text())
        tokens["space"]["small"]["$value"]["value"] = 0.75
        role["$value"] = "{color.blue.dark}"
        with tempfile.TemporaryDirectory() as tmp:
            package = Path(tmp) / design.PACKAGE
            package.mkdir(parents=True)
            (package / "brand.resolver.json").write_bytes((SOURCE.parent / "brand.resolver.json").read_bytes())
            (package / "brand.tokens.json").write_text(json.dumps(tokens))
            (package / "main.prpl").write_text(SOURCE.read_text())
            with self.assertRaisesRegex(ValueError, "Stale"):
                design.brand_css(Path(tmp))
            generated = design.generated(tokens)
            (package / "main.prpl").write_text(generated)
            css = design.brand_css(Path(tmp))
            self.assertIn("small: 0.75", generated)
            self.assertIn("--ds-space-small: 0.75rem", css)
            self.assertIn("accent: is_dark? rgb_token(151, 196, 207", generated)
            self.assertIn("--ds-accent: #97c4cf", css)

    def test_proof(self):
        original = SOURCE.read_text()
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "main.prpl"
            for mask in [31, 15, 31]:
                source.write_text(original.replace("(b5 & 31)", f"(b5 & {mask})"))
                result = subprocess.run([CLI, "prove", source], capture_output=True, text=True)
                output = result.stdout + result.stderr
                if mask == 31:
                    self.assertEqual(result.returncode, 0, output)
                    self.assertIn("2 proved, 0 not proved", output)
                    self.assertIn("4 obligation(s)", output)
                else:
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("FAILED RGB565", output)
                    self.assertIn("counterexample", output.lower())

    def test_samples(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "thermostat"
            subprocess.run([CLI, "build", "--backend", "c11", "-o", binary, SOURCE], check=True)

            def read(motion, k, z):
                args = ["--json", "dark", "standard", motion, "en", "control", "21", "false", "auto",
                        str(k), str(z), "75", "", "+", "settings", "eco", "reset", "cancel"]
                frame = json.loads(subprocess.check_output([binary, *args]))
                self.assertEqual(frame["state"], {
                    "temp_c": 22, "eco": True, "mode": "auto", "screen": "settings", "notice": "cancel",
                })
                return frame["spring"]

            for k in range(100, 1201, 20):
                for z in range(30, 121, 5):
                    spring = read("full", k, z)
                    pts = spring["pts"]
                    self.assertEqual(len(pts), 21)
                    self.assertEqual(pts[0], 0)
                    self.assertTrue(all(0 <= p <= 1.373 for p in pts), (k, z, pts))
                    if z >= 100:
                        self.assertEqual(pts, sorted(pts))
                    for p, q in zip(pts[::2], spring["q214"], strict=True):
                        self.assertLess(abs(p - q / 16384), 0.00054)
                    if k == 700 and z == 100:
                        for i, p in enumerate(pts):
                            x = math.sqrt(k) * i * spring["duration_ms"] / 20000
                            self.assertAlmostEqual(p, 1 - (1 + x) * math.exp(-x), delta=0.000501)
            self.assertEqual(read("none", 700, 90)["pts"], [1] * 21)
            self.assertEqual(read("reduced", 700, 90)["pts"], [i / 20 for i in range(21)])


if __name__ == "__main__":
    unittest.main()
