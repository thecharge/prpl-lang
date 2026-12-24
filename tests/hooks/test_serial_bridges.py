"""Passive discovery must leave attached ports untouched and board identity unresolved."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[2] / "scripts"
sys.path.insert(0, str(SCRIPTS))
from inspect_serial_bridges import discover


class DiscoveryTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.tty = self.root / "tty"
        self.tty.mkdir()

    def attach(self, port):
        entry = self.tty / port
        entry.mkdir()
        usb = self.root / "usb" / port
        device = usb / "interface" / "serial"
        device.mkdir(parents=True)
        (entry / "device").symlink_to(device)
        (usb / "idVendor").write_text("10C4\n")
        (usb / "idProduct").write_text("ea60\n")
        (usb / "serial").write_text("fixture-private")
        driver = self.root / "drivers" / "cp210x"
        driver.mkdir(parents=True, exist_ok=True)
        (device / "driver").symlink_to(driver)
        return usb

    def test_multiple_bridges_never_select_a_board_or_expose_serials(self):
        (self.tty / "ttyS0").mkdir()
        self.assertEqual(discover(self.tty)["ports"], [])
        self.attach("ttyUSB1")
        self.attach("ttyACM0")
        found = discover(self.tty)["ports"]
        self.assertEqual([item["port"] for item in found], ["/dev/ttyACM0", "/dev/ttyUSB1"])
        for item in found:
            self.assertEqual(item["usb_id"], "10c4:ea60")
            self.assertEqual(item["driver"], "cp210x")
            for key in ("mcu", "module", "board_revision"):
                self.assertIsNone(item[key])
        self.assertNotIn("fixture-private", str(found))

    def test_unplug_and_invalid_metadata_recover(self):
        (self.tty / "ttyUSB0").mkdir()
        device = self.attach("ttyUSB2")
        path = device / "idProduct"
        path.write_text("invalid")
        self.assertEqual([item["usb_id"] for item in discover(self.tty)["ports"]], [None, None])
        path.write_text("EA60")
        self.assertEqual(discover(self.tty)["ports"][1]["usb_id"], "10c4:ea60")

    def test_rejects_an_active_probe(self):
        out = subprocess.run([sys.executable, "-B", SCRIPTS / "inspect_serial_bridges.py", "--probe"],
                             capture_output=True)
        self.assertNotEqual(out.returncode, 0)
        self.assertEqual(out.stdout, b"")


if __name__ == "__main__":
    unittest.main()
