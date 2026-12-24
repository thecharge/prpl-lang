"""An archived run from another generator or another journal cannot populate the page."""
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/"scripts"))
import ledger_results


class Results(unittest.TestCase):
    def test_receipt_identity(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            sales = root/"examples/finance_ledger/scale/main.prpl"
            sales.parent.mkdir(parents=True)
            folder = root/"benchmarks/ledger_scale"
            folder.mkdir(parents=True)
            paths = [sales, *(folder/name for name in ledger_results.FILES)]
            for path in paths:
                shutil.copyfile(ROOT/path.relative_to(root),path)
            for path in paths:
                original = path.read_bytes()
                path.write_bytes(original+b" ")
                with self.assertRaisesRegex(ValueError,"digest"):
                    ledger_results.section(root)
                path.write_bytes(original)
                self.assertEqual(ledger_results.section(root).count("<circle"),60)

    def test_bundle(self):
        with ZipFile(ROOT/"site/benchmarks/ledger_scale.zip") as archive:
            self.assertEqual(len(archive.namelist()),6)
            for name in archive.namelist():
                self.assertEqual(archive.read(name),(ROOT/name).read_bytes())


if __name__=="__main__":
    unittest.main()
