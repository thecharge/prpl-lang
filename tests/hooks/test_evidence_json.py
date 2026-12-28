"""Verify typed EvidenceLevel JSON across prove, test, and graph gates (Task 7.6)."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


class EvidenceJsonTests(unittest.TestCase):
    def run_json(self, args, cwd=None):
        res = subprocess.run(
            [str(CLI), *args],
            cwd=cwd,
            capture_output=True,
            text=True,
            timeout=60,
        )
        data = json.loads(res.stdout)
        return res.returncode, data

    def test_prove_json_evidence_levels(self):
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            ok = work_p / "prove_ok.prpl"
            fail = work_p / "prove_fail.prpl"
            bounded = work_p / "prove_bounded.prpl"
            ok.write_text(asset_text("hooks/test_evidence_json/prove_ok.prpl"), encoding="utf-8")
            fail.write_text(asset_text("hooks/test_evidence_json/prove_fail.prpl"), encoding="utf-8")
            bounded.write_text(asset_text("hooks/test_evidence_json/prove_bounded.prpl"), encoding="utf-8")

            code, data = self.run_json(["prove", "--json", str(ok)])
            self.assertEqual(code, 0, data)
            self.assertEqual(data["evidence"], "PROVED")
            self.assertEqual(data["proved"], 1)
            self.assertEqual(data["failed"], 0)

            code, data = self.run_json(["prove", "--json", str(fail)])
            self.assertEqual(code, 1, data)
            self.assertEqual(data["evidence"], "FAILED")
            self.assertEqual(data["failed"], 1)

            code, data = self.run_json(["prove", "--json", "--accept-bounded", str(bounded)])
            self.assertEqual(code, 0, data)
            self.assertEqual(data["evidence"], "BOUNDED")
            self.assertEqual(data["bounded"], 1)

            code, data = self.run_json(["prove", "--json", str(bounded)])
            self.assertEqual(code, 1, data)
            self.assertEqual(data["evidence"], "FAILED")

    def test_test_json_evidence_levels(self):
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            ok = work_p / "test_ok.prpl"
            fail = work_p / "test_fail.prpl"
            ok.write_text(asset_text("hooks/test_evidence_json/test_ok.prpl"), encoding="utf-8")
            fail.write_text(asset_text("hooks/test_evidence_json/test_fail.prpl"), encoding="utf-8")

            code, data = self.run_json(["test", "--vm", "--json", str(ok)])
            self.assertEqual(code, 0, data)
            self.assertEqual(data["evidence"], "TESTED")

            code, data = self.run_json(["test", "--vm", "--json", str(fail)])
            self.assertEqual(code, 1, data)
            self.assertEqual(data["evidence"], "FAILED")

    def test_graph_gates_json_evidence_level(self):
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            db = work_p / "hg.db"
            (work_p / "Cargo.toml").write_text(
                '[workspace]\nmembers = []\n[workspace.package]\nversion = "1.0.0"\n'
                '[workspace.lints.rust]\nunsafe_code = "forbid"\n',
                encoding="utf-8",
            )
            (work_p / "VERSION").write_text("1.0.0\n", encoding="utf-8")
            idx = subprocess.run(
                [str(CLI), "graph", "index", "--db", str(db)],
                cwd=work,
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(idx.returncode, 0, idx.stderr)

            code, data = self.run_json(["graph", "gates", "--db", str(db), "--json"], cwd=work)
            self.assertEqual(code, 1, data)
            self.assertFalse(data["passed"])
            self.assertEqual(data["evidence"], "FAILED")

            (work_p / "security").mkdir(parents=True, exist_ok=True)
            (work_p / "security" / "stride.toml").write_text(
                '[Spoofing]\ntest_s1 = "control"\n',
                encoding="utf-8",
            )
            (work_p / "formal").mkdir(parents=True, exist_ok=True)
            (work_p / "formal" / "proof.smt2").write_text("(check-sat)\n", encoding="utf-8")
            idx2 = subprocess.run(
                [str(CLI), "graph", "index", "--db", str(db)],
                cwd=work,
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(idx2.returncode, 0, idx2.stderr)

            code2, data2 = self.run_json(["graph", "gates", "--db", str(db), "--json"], cwd=work)
            self.assertEqual(code2, 0, data2)
            self.assertTrue(data2["passed"])
            self.assertEqual(data2["evidence"], "PROVED")


if __name__ == "__main__":
    unittest.main()
