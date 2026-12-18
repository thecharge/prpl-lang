"""A missing runner, skipped assertion, or stale result must stop delivery."""

import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from verify_journeys import JOURNEYS, execute, verify
from verify_release_assets import digest


class JourneyResults(unittest.TestCase):
    def test_requires_output_and_successful_exit(self):
        with TemporaryDirectory() as work:
            for body, expected in [("pass", (0, False)), ("print('passed')", (0, True)),
                                   ("print('passed'); raise SystemExit(2)", (2, True))]:
                result = execute("fixture", [sys.executable, "-c", body], "passed", Path(work))
                self.assertEqual((result["exit"], result["observed"]), expected)
            with self.assertRaises(FileNotFoundError):
                execute("fixture", [Path(work) / "missing"], "passed", Path(work))

    def test_requires_each_result_from_this_candidate(self):
        self.assertEqual(set(JOURNEYS), {"cli", "native-lsp", "desktop", "browser", "container", "docs"})
        identity = {"commit": "abc", "compiler_sha256": "def"}
        with TemporaryDirectory() as work:
            directory = Path(work)
            results = {}
            for name, (_, expected) in JOURNEYS.items():
                log = directory / (name + ".log")
                log.write_text(expected + "\n")
                results[name] = {"exit": 0, "observed": True, "log_sha256": digest(log)}
            receipt = directory / "results.json"
            def save(rows):
                receipt.write_text(json.dumps({"candidate": identity, "journeys": rows}))
            save(results)
            verify(directory, identity)
            with self.assertRaises(ValueError):
                verify(directory, identity | {"compiler_sha256": "changed"})
            for name in JOURNEYS:
                save({key: value for key, value in results.items() if key != name})
                with self.assertRaises(ValueError):
                    verify(directory, identity)
            save(results)
            (directory / "docs.log").write_text("0 tests\n")
            with self.assertRaises(ValueError):
                verify(directory, identity)
            receipt.unlink()
            with self.assertRaises(FileNotFoundError):
                verify(directory, identity)


if __name__ == "__main__":
    unittest.main()
