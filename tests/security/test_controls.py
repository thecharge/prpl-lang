"""The STRIDE reference must agree with the executable test inventory."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from controls import check_guide, load_controls, validate_controls


class ControlTests(unittest.TestCase):
    def test_inventory_and_category_loss(self):
        controls = load_controls()
        names = {name for cases in controls.values() for name in cases}
        validate_controls(controls, names)
        with self.assertRaises(ValueError):
            validate_controls(controls, names - {next(iter(names))})
        with self.assertRaises(ValueError):
            validate_controls(controls, names | {"test_extra"})
        with self.assertRaises(ValueError):
            validate_controls(dict(controls, Spoofing={}), names)

    def test_drift_and_recovery(self):
        with TemporaryDirectory() as work:
            path = Path(work) / "guide.md"
            path.write_text("stale")
            controls = load_controls()
            with self.assertRaises(ValueError):
                check_guide(controls, False, path)
            check_guide(controls, True, path)
            check_guide(controls, False, path)
            self.assertIn("## Repudiation", path.read_text())


if __name__ == "__main__":
    unittest.main()
