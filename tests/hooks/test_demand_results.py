"""An input change must invalidate the dashboard and the runnable project."""
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts"))
import demand_results as demand


class Results(unittest.TestCase):
    def test_digest(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            report = demand.FOLDER/"runs.json"
            files = [report, demand.FOLDER/"pickups.hours", *map(Path, json.loads((ROOT/report).read_bytes())["files"])]
            for path in files:
                (folder/path).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT/path, folder/path)
            for path in files:
                with self.subTest(path=path):
                    (folder/path).write_bytes((ROOT/path).read_bytes()+b" ")
                    with self.assertRaisesRegex(ValueError, "digest"):
                        demand.section(folder)
                    with self.assertRaisesRegex(ValueError, "digest"):
                        demand.copy_results(folder, folder/"site")
                    shutil.copyfile(ROOT/path, folder/path)
            self.assertEqual(len(demand.verified(folder)), 9)

    def test_published_panel(self):
        site = ROOT/"site"
        report = demand.FOLDER/"runs.json"
        self.assertEqual((site/report).read_bytes(), (ROOT/report).read_bytes())
        self.assertEqual((site/"benchmarks.html").read_text().count(demand.section(ROOT)), 1)

    def test_archive(self):
        with tempfile.TemporaryDirectory() as work:
            destination = Path(work)
            demand.copy_results(ROOT, destination)
            packed = Path("benchmarks/measurements.zip")
            self.assertEqual((destination/packed).read_bytes(), (ROOT/"site"/packed).read_bytes())
            with ZipFile(destination/packed) as archive:
                for folder, files in demand.PROJECT.items():
                    for name in files:
                        self.assertEqual(archive.read(str(folder/name)), (ROOT/folder/name).read_bytes())


if __name__ == "__main__":
    unittest.main()
