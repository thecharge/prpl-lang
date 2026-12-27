"""Verify publication against a delayed edge response and changed local inputs."""
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import verify_live_pages as live


class Live(unittest.TestCase):
    def setUp(self):
        self.site = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for name in live.PATHS:
            path = self.site / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(name.encode())

    def fetch(self, url):
        self.assertTrue(url.startswith(live.ORIGIN))
        return (url.removeprefix(live.ORIGIN).partition("?")[0] or "index.html").encode()

    def test_stale_report_and_recovery(self):
        stale = {"report.html"}

        def edge(url):
            return b"old" if any(item in url for item in stale) else self.fetch(url)

        with self.assertRaisesRegex(ValueError, "report.html"):
            live.verify(self.site, edge, 1)
        result = live.verify(self.site, edge, 2, lambda _: stale.clear())
        self.assertEqual(set(result), set(live.PATHS))

    def test_local_change(self):
        def changed(url):
            if "report.html" in url:
                (self.site / "docs.html").write_bytes(b"edited")
            return self.fetch(url)

        with self.assertRaisesRegex(ValueError, "Site changed"):
            live.verify(self.site, changed, 1)
        (self.site / "docs.html").write_bytes(b"docs.html")
        self.assertEqual(len(live.verify(self.site, self.fetch)), len(live.PATHS))


if __name__ == "__main__":
    unittest.main()
