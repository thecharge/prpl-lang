"""Check the exact source offered by each published browser project."""

import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from generate_web_bundle_data import build_projects, bundle_file


class IdeExamples(unittest.TestCase):
    def test_published_projects_match_the_sources_and_formatter(self):
        projects = build_projects()
        published = ROOT / "site/ide/projects.json"
        bundle_file(published, projects, check=True)
        with TemporaryDirectory(prefix="prpl-ide-examples-") as work:
            source = Path(work) / "main.prpl"
            for project in json.loads(published.read_text()):
                for name, code in project["files"].items():
                    if name.endswith(".prpl"):
                        with self.subTest(project=project["id"], name=name):
                            self.assertTrue(code.strip())
                            source.write_text(code)
                            result = subprocess.run([self.cli, "fmt", "--check", source], capture_output=True)
                            self.assertEqual(result.returncode, 0, result.stdout.decode())

    def test_stale_bundle_fails_until_regenerated(self):
        projects = build_projects()
        with TemporaryDirectory(prefix="prpl-ide-drift-") as work:
            bundle = Path(work) / "projects.json"
            bundle_file(bundle, projects, check=False)
            stale = json.loads(bundle.read_text())
            project = next(project for project in stale if project["id"] == "account_types")
            project["files"]["main.prpl"] += "\nprint(0)\n"
            bundle_file(bundle, stale, check=False)
            with self.assertRaisesRegex(ValueError, "Stale IDE bundle"):
                bundle_file(bundle, projects, check=True)
            bundle_file(bundle, projects, check=False)
            bundle_file(bundle, projects, check=True)


if __name__ == "__main__":
    IdeExamples.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
