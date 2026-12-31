#!/usr/bin/env python3
"""Tests for hypergraph-scoped .githooks/pre-push (Task 3.13)."""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
ZERO_OID = "0" * 40


class PrePushScopedTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="prpl-prepush-scoped-")
        self.work = Path(self._tmp.name)
        self.repo = self.work / "repo"
        self.repo.mkdir()
        self.home = self.work / "home"
        self.home.mkdir()
        self.runner_log = self.work / "runner.log"
        self.graph_log = self.work / "graph.log"
        self.prose_log = self.work / "prose.log"
        self.receipt_path = self.work / "scoped-receipt.json"
        self._init_fixture_repo()

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def _env(self) -> dict[str, str]:
        env = dict(os.environ)
        env["HOME"] = str(self.home)
        env["PRPL_TASK_BIN"] = str(self.fake_runner)
        env["PRPL_BIN"] = str(self.fake_prpl)
        env["PRPL_PREPUSH_RECEIPT"] = str(self.receipt_path)
        return env

    def _git(self, *args: str) -> str:
        proc = subprocess.run(
            ["git", *args],
            cwd=self.repo,
            env=self._env(),
            text=True,
            capture_output=True,
            check=True,
        )
        return proc.stdout.strip()

    def _init_fixture_repo(self) -> None:
        self.fake_runner = self.work / "fake-prpl-task"
        self.fake_runner.write_text(
            f"#!/bin/sh\necho \"$*\" >> '{self.runner_log}'\nexit 0\n",
            encoding="utf-8",
        )
        self.fake_runner.chmod(0o755)

        self.fake_prpl = self.work / "fake-prpl"
        self.fake_prpl.write_text(
            f"""#!/usr/bin/env python3
import sys
with open({str(self.graph_log)!r}, "a", encoding="utf-8") as fh:
    fh.write(" ".join(sys.argv[1:]) + "\\n")
if sys.argv[1:3] == ["graph", "affected"]:
    for p in sys.argv[3:]:
        print(p)
    sys.exit(0)
sys.exit(1)
""",
            encoding="utf-8",
        )
        self.fake_prpl.chmod(0o755)

        self._git("init", "-q", "-b", "main")
        self._git("config", "user.email", "test@prpl.dev")
        self._git("config", "user.name", "PRPL Test")

        shutil.copytree(ROOT / ".githooks", self.repo / ".githooks")
        (self.repo / ".githooks/pre-push").chmod(0o755)
        (self.repo / "scripts").mkdir()
        for name in ("release_receipts.py", "release_toolchain.sh", "release_tags.sh"):
            shutil.copy2(ROOT / "scripts" / name, self.repo / "scripts" / name)
        (self.repo / "scripts/check_prose.py").write_text(
            f"import sys\nwith open({str(self.prose_log)!r}, 'a', encoding='utf-8') as f:\n    f.write(' '.join(sys.argv[1:]) + '\\n')\n",
            encoding="utf-8",
        )
        (self.repo / ".gitignore").write_text("target/\n", encoding="utf-8")
        (self.repo / "Cargo.toml").write_text(
            '[package]\nname = "fixture"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        (self.repo / "Taskfile.yml").write_text("version: '3'\n", encoding="utf-8")
        (self.repo / "VERSION").write_text("0.1.0\n", encoding="utf-8")
        (self.repo / "crates/demo/src").mkdir(parents=True)
        (self.repo / "crates/demo/src/lib.rs").write_text("pub fn ok() -> u32 { 1 }\n", encoding="utf-8")
        (self.repo / "docs").mkdir()
        (self.repo / "docs/guide.md").write_text("# Guide\n\nInitial docs.\n", encoding="utf-8")
        (self.repo / "site").mkdir()
        (self.repo / "site/index.html").write_text(
            '<html><body><a href="page.html">Page</a></body></html>\n',
            encoding="utf-8",
        )
        (self.repo / "site/page.html").write_text("<html><body>OK</body></html>\n", encoding="utf-8")
        self._git("add", "-A")
        self._git("commit", "-q", "-m", "chore: initial fixture")
        self.base_oid = self._git("rev-parse", "HEAD")

    def _run_hook(self, stdin_lines: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [str(self.repo / ".githooks/pre-push"), "origin", "https://example.invalid/repo.git"],
            cwd=self.repo,
            env=self._env(),
            input=stdin_lines,
            text=True,
            capture_output=True,
            timeout=30,
        )

    def test_docs_only_push_skips_full_verify_and_issues_scoped_receipt(self) -> None:
        (self.repo / "docs/guide.md").write_text("# Guide\n\nUpdated docs.\n", encoding="utf-8")
        self._git("add", "docs/guide.md")
        self._git("commit", "-q", "-m", "docs: update guide")
        head = self._git("rev-parse", "HEAD")

        t0 = time.monotonic()
        res = self._run_hook(f"refs/heads/main {head} refs/heads/main {self.base_oid}\n")
        elapsed = time.monotonic() - t0
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        self.assertLess(elapsed, 10.0)
        self.assertFalse(self.runner_log.exists(), "docs-only push must not invoke full verify-all")
        self.assertIn("docs/guide.md", self.prose_log.read_text(encoding="utf-8"))
        self.assertIn("graph affected docs/guide.md", self.graph_log.read_text(encoding="utf-8"))

        receipt = json.loads(self.receipt_path.read_text(encoding="utf-8"))
        self.assertEqual(receipt["scope"], "docs-only")
        self.assertEqual(receipt["commit"], head)
        self.assertEqual(receipt["gates_run"], ["prose"])
        self.assertEqual(len(receipt["receipt_digest"]), 64)

    def test_gh_pages_push_verifies_subtree_parity_and_links_without_no_verify(self) -> None:
        site_tree = self._git("rev-parse", "HEAD:site")
        gh_oid = self._git("commit-tree", site_tree, "-m", "pages: publish site")
        self._git("update-ref", "refs/heads/gh-pages", gh_oid)

        res = self._run_hook(f"refs/heads/gh-pages {gh_oid} refs/heads/gh-pages {ZERO_OID}\n")
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        self.assertFalse(self.runner_log.exists(), "gh-pages push must not invoke full verify-all")
        self.assertIn("gh-pages verified", res.stderr)
        receipt = json.loads(self.receipt_path.read_text(encoding="utf-8"))
        self.assertEqual(receipt["scope"], "gh-pages")

        # Broken link in site/ + gh-pages must fail closed.
        (self.repo / "site/index.html").write_text(
            '<html><body><a href="missing.html">Broken</a></body></html>\n',
            encoding="utf-8",
        )
        self._git("add", "site/index.html")
        self._git("commit", "-q", "-m", "site: introduce broken link")
        bad_tree = self._git("rev-parse", "HEAD:site")
        bad_gh_oid = self._git("commit-tree", bad_tree, "-m", "pages: broken")
        self._git("update-ref", "refs/heads/gh-pages", bad_gh_oid)

        bad_res = self._run_hook(f"refs/heads/gh-pages {bad_gh_oid} refs/heads/gh-pages {gh_oid}\n")
        self.assertNotEqual(bad_res.returncode, 0)
        self.assertIn("Broken local site links", bad_res.stderr)

        # Subtree parity mismatch (stale gh-pages commit vs HEAD:site) must fail closed.
        parity_res = self._run_hook(f"refs/heads/gh-pages {gh_oid} refs/heads/gh-pages {ZERO_OID}\n")
        self.assertNotEqual(parity_res.returncode, 0)
        self.assertIn("does not match HEAD:site", parity_res.stderr)

    def test_rust_crate_push_invokes_full_task_verification(self) -> None:
        (self.repo / "crates/demo/src/lib.rs").write_text("pub fn ok() -> u32 { 2 }\n", encoding="utf-8")
        self._git("add", "crates/demo/src/lib.rs")
        self._git("commit", "-q", "-m", "feat: bump demo crate")
        head = self._git("rev-parse", "HEAD")

        res = self._run_hook(f"refs/heads/main {head} refs/heads/main {self.base_oid}\n")
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        self.assertTrue(self.runner_log.exists(), "Rust-crate push must invoke prpl-task verify-all")
        self.assertIn("verify-all", self.runner_log.read_text(encoding="utf-8"))
        self.assertFalse(self.prose_log.exists(), "Rust-crate push should not take docs-only fast path")

    def test_hypergraph_affected_expansion_into_rust_crate_forces_full_verify(self) -> None:
        self.fake_prpl.write_text(
            "#!/usr/bin/env python3\nimport sys\nif sys.argv[1:3] == ['graph', 'affected']:\n    print('crates/demo/src/lib.rs')\n    sys.exit(0)\nsys.exit(1)\n",
            encoding="utf-8",
        )
        self.fake_prpl.chmod(0o755)
        (self.repo / "docs/guide.md").write_text("# Guide\n\nExpanded.\n", encoding="utf-8")
        self._git("add", "docs/guide.md")
        self._git("commit", "-q", "-m", "docs: triggers crate closure")
        head = self._git("rev-parse", "HEAD")

        res = self._run_hook(f"refs/heads/main {head} refs/heads/main {self.base_oid}\n")
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        self.assertTrue(self.runner_log.exists(), "Hypergraph expansion into crates/ must force verify-all")


if __name__ == "__main__":
    unittest.main()
