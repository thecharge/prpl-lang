"""Rehearse release retries on a local bare remote and an isolated asset store."""

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from release_publication import inventory, publish, retain

TAG = "v1.0.0-alpha.5"


class RetryRelease(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.dist = self.root / "dist"
        self.dist.mkdir()
        for name in ("notes.md", "cli.tar.gz", "SHA256SUMS.txt"):
            (self.dist / name).write_text(name)
        self.local = inventory(self.dist)
        self.release = {"tag_name": TAG, "draft": False, "prerelease": True, "assets": []}
        self.calls = []
        self.remote = self.root / "origin"
        subprocess.run(["git", "init", "-q", "--bare", self.remote], check=True)

    def simulate_upload(self, args):
        self.calls.append(args)
        self.assertEqual(args[:4], ["gh", "release", "upload", TAG])
        for path in args[4:]:
            self.release["assets"].append({"name": path.name, "digest": self.local[path.name]})

    def resume(self):
        publish(self.dist, TAG, self.dist / "notes.md", lambda _: self.release, self.simulate_upload)

    def test_interrupted_source_push_resumes_with_only_missing_bytes(self):
        checkout = self.root / "source"
        subprocess.run(["git", "init", "-q", "-b", "main", checkout], check=True)
        git = ["git", "-C", checkout]
        subprocess.run([*git, "-c", "user.name=Release Test", "-c", "user.email=release@example.invalid",
                        "commit", "-q", "--allow-empty", "-m", "source"], check=True)
        subprocess.run([*git, "push", "-q", self.remote, "main"], check=True)
        head = subprocess.check_output([*git, "rev-parse", "HEAD"]).strip()
        self.assertEqual(subprocess.check_output(["git", "--git-dir", self.remote,
                                                  "rev-parse", "refs/heads/main"]).strip(), head)
        subprocess.run([*git, "remote", "add", "origin", self.remote], check=True)

        def check_tags():
            return subprocess.run(
                ["bash", "-ec", 'source "$1"; fail() { echo "$*" >&2; exit 1; }; '
                 'TAG="$2"; HEAD_SHA="$3"; PAGES_ONLY=0; check_tag_identity; remote_tag_commit',
                 "tag-fixture", ROOT / "scripts/release_tags.sh", TAG, head.decode()],
                cwd=checkout, capture_output=True, text=True,
            )

        self.assertEqual(check_tags().returncode, 0)
        subprocess.run([*git, "tag", TAG], check=True)
        subprocess.run([*git, "push", "-q", "origin", f"refs/tags/{TAG}"], check=True)
        self.assertEqual(check_tags().stdout.strip(), head.decode())
        # A retry can have only the remote tag. Test the annotated form independently.
        subprocess.run([*git, "-c", "user.name=Release Test", "-c", "user.email=release@example.invalid",
                        "tag", "-fa", TAG, "-m", "annotated"], check=True)
        subprocess.run([*git, "push", "-q", "--force", "origin", f"refs/tags/{TAG}"], check=True)
        subprocess.run([*git, "tag", "-d", TAG], check=True)
        self.assertEqual(check_tags().stdout.strip(), head.decode())
        self.release["assets"] = [{"name": "cli.tar.gz", "digest": self.local["cli.tar.gz"]}]
        self.resume()
        self.assertEqual([p.name for p in self.calls[0][4:]], ["SHA256SUMS.txt", "notes.md"])
        self.resume()
        self.assertEqual(len(self.calls), 1)
        self.assertEqual({a["name"]: a["digest"] for a in self.release["assets"]}, self.local)

        subprocess.run([*git, "-c", "user.name=Release Test", "-c", "user.email=release@example.invalid",
                        "commit", "-q", "--allow-empty", "-m", "unexpected tag target"], check=True)
        subprocess.run([*git, "tag", TAG], check=True)
        subprocess.run([*git, "push", "-q", "--force", "origin", f"refs/tags/{TAG}"], check=True)
        subprocess.run([*git, "tag", "-d", TAG], check=True)
        conflict = check_tags()
        self.assertNotEqual(conflict.returncode, 0)
        self.assertIn("Existing tag", conflict.stderr)

    def test_conflict_fails_before_first_write(self):
        for state in ({"tag_name": "v1.0.0"}, {"draft": True}, {"prerelease": False},
                      {"assets": [{"name": "notes.md", "digest": "sha256:wrong"}]},
                      {"assets": [{"name": "extra", "digest": None}]}):
            with self.subTest(state=state):
                with self.assertRaises(ValueError):
                    publish(self.dist, TAG, self.dist / "notes.md", lambda _: self.release | state,
                            lambda args: self.fail(f"unexpected write: {args}"))

    def test_preserves_verified_directory_and_rejects_different_retry(self):
        again = self.root / "rebuilt"
        shutil.copytree(self.dist, again)
        retain(again, self.dist)
        self.assertEqual(inventory(self.dist), self.local)
        (again / "cli.tar.gz").write_text("different")
        with self.assertRaises(ValueError):
            retain(again, self.dist)
        self.assertEqual(inventory(self.dist), self.local)


if __name__ == "__main__":
    unittest.main()
