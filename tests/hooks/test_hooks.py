#!/usr/bin/env python3
"""Automated E2E test suite for versioned local git hooks (.githooks/).

Runs every hook inside isolated temporary git repositories and cleans up
all temporary files automatically on exit.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent


def run(cmd: list[str], cwd: Path, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    merged = dict(os.environ)
    merged["PATH"] = f"{Path.home() / '.local/bin'}:{Path.home() / '.cargo/bin'}:{merged.get('PATH', '')}"
    if env:
        merged.update(env)
    return subprocess.run(cmd, cwd=cwd, env=merged, capture_output=True, text=True, check=False)


def init_temp_repo(tmp: Path) -> Path:
    repo = tmp / "repo"
    repo.mkdir()
    run(["git", "init", "-q"], repo)
    run(["git", "config", "user.email", "test@prpl.dev"], repo)
    run(["git", "config", "user.name", "PRPL Test"], repo)
    shutil.copytree(ROOT / ".githooks", repo / ".githooks")
    shutil.copytree(ROOT / "styles", repo / "styles")
    shutil.copy2(ROOT / ".vale.ini", repo / ".vale.ini")
    shutil.copy2(ROOT / ".gitleaks.toml", repo / ".gitleaks.toml")
    (repo / "scripts").mkdir()
    shutil.copy2(ROOT / "scripts/check_prose.py", repo / "scripts/check_prose.py")
    shutil.copy2(ROOT / "scripts/clean.sh", repo / "scripts/clean.sh")
    for hook in (repo / ".githooks").iterdir():
        hook.chmod(0o755)
    (repo / "scripts/clean.sh").chmod(0o755)
    run(["git", "config", "core.hooksPath", ".githooks"], repo)
    return repo


def assert_fail(res: subprocess.CompletedProcess[str], label: str) -> None:
    if res.returncode == 0:
        raise AssertionError(f"Expected failure for '{label}', but command succeeded:\n{res.stdout}\n{res.stderr}")
    print(f"PASS [reject] {label}")


def assert_ok(res: subprocess.CompletedProcess[str], label: str) -> None:
    if res.returncode != 0:
        raise AssertionError(f"Expected success for '{label}', got exit {res.returncode}:\n{res.stdout}\n{res.stderr}")
    print(f"PASS [accept] {label}")


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="prpl-hooks-test-") as td:
        tmp = Path(td)
        repo = init_temp_repo(tmp)

        # 1. Valid commit succeeds
        (repo / "guide.md").write_text("# Guide\nPRPL runs fast on every target.\n", encoding="utf-8")
        assert_ok(run(["git", "add", "guide.md"], repo), "stage clean markdown")
        assert_ok(run(["git", "commit", "-m", "docs: add short guide"], repo), "valid conventional commit")

        # 2. commit-msg rejects non-conventional message
        (repo / "guide.md").write_text("# Guide\nPRPL compiles cleanly.\n", encoding="utf-8")
        run(["git", "add", "guide.md"], repo)
        assert_fail(run(["git", "commit", "-m", "updated stuff"], repo), "non-conventional commit message")

        # 3. commit-msg rejects >20-word subject
        long_msg = "docs: " + " ".join(["word"] * 22)
        assert_fail(run(["git", "commit", "-m", long_msg], repo), "commit subject over 20 words")
        run(["git", "reset", "-q", "HEAD", "guide.md"], repo)

        # 4. pre-commit rejects staged junk/temp files
        (repo / "scratch.tmp").write_text("temp\n", encoding="utf-8")
        run(["git", "add", "-f", "scratch.tmp"], repo)
        assert_fail(run(["git", "commit", "-m", "chore: stage junk"], repo), "staged temp/junk file")
        run(["git", "reset", "-q", "HEAD", "scratch.tmp"], repo)
        (repo / "scratch.tmp").unlink()

        # 5. pre-commit rejects >20-word sentence or banned synonym (Vale + STE)
        (repo / "bad.md").write_text(
            "# Bad\nWe utilize tools to perform an investigation in a very long sentence that clearly exceeds twenty words total.\n",
            encoding="utf-8",
        )
        run(["git", "add", "bad.md"], repo)
        assert_fail(run(["git", "commit", "-m", "docs: add bad prose"], repo), "Vale + STE prose violation")
        run(["git", "reset", "-q", "HEAD", "bad.md"], repo)
        (repo / "bad.md").unlink()

        # 6. pre-commit rejects leaked secret via Gitleaks
        if shutil.which("gitleaks") or (Path.home() / ".local/bin/gitleaks").exists():
            fake_key = "ghp_" + ("aB9xQ2mK7pL4" * 3)
            (repo / "secret.txt").write_text(f"github_token = \"{fake_key}\"\n", encoding="utf-8")
            run(["git", "add", "secret.txt"], repo)
            assert_fail(run(["git", "commit", "-m", "chore: add key"], repo), "leaked secret blocked by gitleaks")
            run(["git", "reset", "-q", "HEAD", "secret.txt"], repo)
            (repo / "secret.txt").unlink()

            # A real match in a previously excluded bundle must still block the commit.
            vendor = repo / "web/vendor/mermaid.min.js"
            vendor.parent.mkdir(parents=True)
            bundle = (ROOT / "web/vendor/mermaid.min.js").read_text()
            start = bundle.index("g.keyCount,")
            counter = bundle[start:bundle.index(";", start) + 1]
            assert counter.endswith("g.atlasCount;")
            vendor.write_text(f'{counter}\ngithub_token = "{fake_key}"\n')
            assert_ok(run(["git", "add", str(vendor)], repo), "stage vendor fixture")
            blocked = run(["git", "commit", "-m", "chore: update bundle"], repo)
            assert_fail(blocked, "vendor file still scanned")
            vendor.write_text(counter + "\n")
            assert_ok(run(["git", "add", str(vendor)], repo), "stage harmless counter")
            assert_ok(run(["git", "commit", "-m", "chore: update bundle"], repo), "allow exact counter")

        runtime_src = repo / "crates/prpl-backend-c11/c_src/existing.c"
        runtime_src.parent.mkdir(parents=True)
        runtime_src.write_text("int   value( void ){return 3;}\n")
        assert_ok(run(["git", "add", str(runtime_src)], repo), "stage runtime")
        runtime_src.write_text("int value(void) { return 3; }\n")
        assert_fail(run(["git", "commit", "-m", "fix: change runtime"], repo),
                    "bad staged C11 despite formatted working copy")
        assert_ok(run(["git", "add", str(runtime_src)], repo), "stage formatted runtime")
        assert_ok(run(["git", "commit", "-m", "fix: format runtime"], repo), "formatted runtime")

        # 7. pre-push rejects dirty junk artifact, auto-cleans via trap, and passes when clean
        (repo / "junk.tmp").write_text("leftover\n", encoding="utf-8")
        assert_fail(run([str(repo / ".githooks/pre-push")], repo), "pre-push rejects junk artifact")
        (repo / "junk.tmp").unlink(missing_ok=True)
        assert_ok(run([str(repo / ".githooks/pre-push")], repo), "pre-push passes on clean repo")

        # Exercise the source path with a real, small Cargo project and a failing gate.
        (repo / "src").mkdir()
        (repo / "src/lib.rs").write_text("#[test]\nfn works() {}\n")
        (repo / "Cargo.toml").write_text(
            '[package]\nname = "hook_fixture"\nversion = "0.1.0"\nedition = "2024"\n'
        )
        runtime = repo / "scripts/verify_runtime_c11.sh"
        runtime.write_text("#!/usr/bin/env bash\necho runtime-checked >&2\n")
        runtime.chmod(0o755)
        gate = repo / "scripts/verify_delivery.sh"
        gate.write_text("#!/usr/bin/env bash\necho delivery-rejected >&2\nexit 23\n")
        gate.chmod(0o755)
        rejected = run([str(repo / ".githooks/pre-push")], repo)
        if rejected.returncode != 23 or "delivery-rejected" not in rejected.stderr:
            raise AssertionError(f"source hook did not propagate failure: {rejected.stderr}")

        head = run(["git", "rev-parse", "HEAD"], repo).stdout.strip()
        older = run(["git", "rev-parse", "HEAD~1"], repo).stdout.strip()
        for oid, expected in [(older, "Check out the commit"), (head, "Commit the exact source tree")]:
            result = subprocess.run(
                [str(repo / ".githooks/pre-push"), "origin", "local"],
                input=f"refs/heads/main {oid} refs/heads/main {older}\n",
                cwd=repo, capture_output=True, text=True, check=False,
            )
            if result.returncode == 0 or expected not in result.stderr:
                raise AssertionError(f"unverified source tree accepted: {result.stderr}")

        release = repo / "scripts/verify_release.sh"
        shutil.copy2(ROOT / "scripts/verify_release.sh", release)
        refused = run([str(release)], repo)
        if refused.returncode == 0 or "clean checkout" not in refused.stderr:
            raise AssertionError(f"dirty release was not stopped at entry: {refused.stderr}")

    print("All git hook E2E tests passed and cleaned up.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
