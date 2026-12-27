"""Exercise production packaging isolation with concurrent preparations."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
PREPARE = """
set -eu
source "$ROOT/scripts/package_workspace.sh"
open_package_workspace "$1"
mkdir "$BUILD_WORK/build1" "$BUILD_WORK/build2"
printf '%s' "$2" > "$OUT_DIR/archive"
echo "$BUILD_WORK"
read -r action
[[ "$action" == finish ]] || exit 23
finish_package_workspace "$1"
"""


class PackageWorkspaceTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.neighbor = self.root / "shared"
        self.neighbor.write_bytes(b"unrelated data")

    def prepare(self, name, content):
        process = subprocess.Popen(
            ["bash", "-c", PREPARE, "prepare", self.root / name, content],
            env=dict(os.environ, ROOT=str(ROOT)), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, text=True,
        )
        self.addCleanup(process.kill)
        process.build_work = Path(process.stdout.readline().strip())
        self.assertTrue(process.build_work.is_dir())
        return process

    def finish(self, process, action, code):
        _, error = process.communicate(action + "\n", timeout=10)
        self.assertEqual(process.returncode, code, error)
        self.assertFalse(process.build_work.exists())

    def test_isolated_builds_failure_and_recovery(self):
        first = self.prepare("one", "first")
        second = self.prepare("two", "second")
        for build in ("build1", "build2"):
            self.assertNotEqual(first.build_work, second.build_work)
            for worker in (first, second):
                self.assertTrue((worker.build_work / build).is_dir())
        self.finish(first, "abort", 23)
        self.assertFalse((self.root / "one").exists())
        self.finish(second, "finish", 0)
        self.finish(self.prepare("one", "retry"), "finish", 0)
        self.assertEqual((self.root / "two/archive").read_text(), "second")
        self.assertEqual((self.root / "one/archive").read_text(), "retry")
        self.assertEqual(self.neighbor.read_bytes(), b"unrelated data")
        self.assertFalse(list(self.root.glob(".prpl-package.*")))

    def test_only_the_packaging_task_inherits_clock_samples(self):
        # Exercise the real post-build checks without creating an archive.
        stage = (ROOT / "scripts/package_stage.sh").read_text()
        timing = stage[stage.index('mkdir -p "$ROOT/target/delivery"'):]
        script = """
set -euo pipefail
source "$1/scripts/release_toolchain.sh"
ROOT="$2"
status="$3"
revision=fixture
PRPL_BIN="$(realpath "$BASH")"
compiler_sha256="$(sha256sum "$PRPL_BIN" | cut -d' ' -f1)"
unset PRPL_COMPILER_SHA256 PRPL_PACKAGE_ENDED_NS
export PRPL_PACKAGE_STARTED_NS=caller
package_started=100
packaged_task() {
    [[ "$1" == gate-packaging-time ]]
    [[ "$(printenv PRPL_PACKAGE_STARTED_NS)" == "$package_started" ]]
    [[ "$(printenv PRPL_PACKAGE_ENDED_NS)" == "$package_ended" ]]
    [[ "$package_ended" -gt "$package_started" ]]
    return "$status"
}
""" + timing + """
[[ "$PRPL_PACKAGE_STARTED_NS" == caller && ! -v PRPL_PACKAGE_ENDED_NS ]]
[[ "$PRPL_COMPILER_SHA256" == "$compiler_sha256" ]]
"""
        for status in (23, 0):
            result = subprocess.run(["bash", "-c", script, "timing", ROOT, self.root, str(status)],
                                    text=True, capture_output=True, timeout=10)
            self.assertEqual(result.returncode, status, result.stderr)

    def test_concurrent_writers_preserve_first_complete_archive(self):
        first = self.prepare("same", "first")
        second = self.prepare("same", "second")
        self.finish(first, "finish", 0)
        self.finish(second, "finish", 1)
        self.assertEqual((self.root / "same/archive").read_text(), "first")
        self.assertFalse(list(self.root.glob(".prpl-package.*")))


if __name__ == "__main__":
    unittest.main()
