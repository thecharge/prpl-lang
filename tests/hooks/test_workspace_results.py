"""Replay the receipt checks against changed programs and mismatched measurements."""
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts"))
import workspace_results as results


class Results(unittest.TestCase):
    def test_digest(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            paths = [results.RESULT, *map(Path, results.verified(ROOT)["files"])]
            for path in paths:
                (folder/path).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT/path, folder/path)
            for path in paths:
                with self.subTest(path=path):
                    (folder/path).write_bytes((ROOT/path).read_bytes() + b" ")
                    with self.assertRaisesRegex(ValueError, "digest"):
                        results.section(folder)
                    with self.assertRaisesRegex(ValueError, "digest"):
                        results.copy_results(folder, folder/"output")
                    shutil.copyfile(ROOT/path, folder/path)
            self.assertEqual(results.section(folder), results.section(ROOT))

    def test_mismatch(self):
        report = results.verified(ROOT)
        report["runs"][1]["inputs"]["fixture.py"] = "0"*64
        with self.assertRaisesRegex(ValueError, "Mismatched"):
            results.validate(report)
        report = results.verified(ROOT)
        report["runs"][2]["p99_ms"] += 1
        with self.assertRaisesRegex(ValueError, "p99"):
            results.validate(report)
        report = results.verified(ROOT)
        report["runs"][3]["end_rows"][0] = 0
        with self.assertRaisesRegex(ValueError, "Inactive"):
            results.validate(report)

    def test_download(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            results.copy_results(ROOT, folder)
            zip_path = results.RESULT.with_name("source.zip")
            self.assertEqual((folder/zip_path).read_bytes(), (ROOT/"site"/zip_path).read_bytes())
            with ZipFile(folder/zip_path) as archive:
                for name in archive.namelist():
                    self.assertEqual(archive.read(name), (ROOT/name).read_bytes())


if __name__ == "__main__":
    unittest.main()
