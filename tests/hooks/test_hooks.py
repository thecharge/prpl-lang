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
    shutil.copytree(ROOT / "tooling/standards", repo / "tooling/standards",
                    ignore=shutil.ignore_patterns(".venv", "__pycache__"))
    inventory = repo / "tooling/standards/readers.csv"
    rows = inventory.read_text().splitlines(keepends=True)
    inventory.write_text(rows[0] + "".join(row for row in rows if row.startswith("tooling/standards/")))
    shutil.copytree(ROOT / ".agents/skills/prpl-standards", repo / ".agents/skills/prpl-standards")
    shutil.copy2(ROOT / "AGENTS.md", repo / "AGENTS.md")
    shutil.copy2(ROOT / ".clang-format", repo / ".clang-format")
    assert_ok(run(["git", "add", "tooling/standards", ".agents", "AGENTS.md", ".clang-format"], repo), "stage standards")
    shutil.copy2(ROOT / ".vale.ini", repo / ".vale.ini")
    shutil.copy2(ROOT / ".gitleaks.toml", repo / ".gitleaks.toml")
    (repo / "scripts").mkdir()
    shutil.copy2(ROOT / "scripts/check_prose.py", repo / "scripts/check_prose.py")
    shutil.copy2(ROOT / "scripts/clean.sh", repo / "scripts/clean.sh")
    for helper in ("release_toolchain.sh", "release_tags.sh", "release_stages.py", "release_scope.py", "release_worker.sh",
                   "release_graph.py", "release_graph.txt", "release_policy.txt", "release_checks.txt"):
        shutil.copy2(ROOT / "scripts" / helper, repo / "scripts" / helper)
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


def check_staged_ownership(repo: Path) -> None:
    source = repo / "crates/sample/src/lib.rs"
    source.parent.mkdir(parents=True)
    source.write_text('fn read() { let _ = std::env::var("PRPL_CACHE_DIR"); }\n')
    assert_ok(run(["git", "add", str(source)], repo), "stage misplaced environment key")
    source.write_text('fn read() { let _ = std::env::var(prpl_constants::CACHE_DIR_ENV); }\n')
    rejected = run(["git", "commit", "-m", "test: exercise staged ownership"], repo)
    assert_fail(rejected, "staged ownership survives a working tree correction")
    if "rust-environment-key" not in rejected.stdout + rejected.stderr:
        raise AssertionError(f"Unexpected rejection: {rejected.stderr}")
    assert_ok(run(["git", "add", str(source)], repo), "stage ownership correction")
    inventory = repo / "tooling/standards/readers.csv"
    rows = inventory.read_text().splitlines(keepends=True)
    rows.insert(1, "crates/sample/src/lib.rs,environment,1\n")
    inventory.write_text("".join(rows))
    rejected = run(["git", "commit", "-m", "test: omit reader review"], repo)
    assert_fail(rejected, "staged reader needs a staged review")
    if "Review configuration readers" not in rejected.stdout + rejected.stderr:
        raise AssertionError(rejected.stdout + rejected.stderr)
    assert_ok(run(["git", "add", str(inventory)], repo), "stage the reviewed reader")
    assert_ok(run(["git", "commit", "-m", "test: consume the shared key"], repo), "correct owner")


def check_staged_complexity(repo: Path) -> None:
    source = repo / "classify.py"
    decisions = "".join(f"    if value == {n}: return {n}\n" for n in range(15))
    source.write_text(f"def classify(value):\n{decisions}    return None\n")
    assert_ok(run(["git", "add", source.name], repo), "stage excessive complexity")
    source.write_text("def classify(value):\n    return value if value in range(15) else None\n")
    rejected = run(["git", "commit", "-m", "test: exercise staged complexity"], repo)
    assert_fail(rejected, "staged complexity survives a working tree correction")
    if "classify has complexity 16 (maximum 15)" not in rejected.stdout + rejected.stderr:
        raise AssertionError(rejected.stdout + rejected.stderr)
    assert_ok(run(["git", "add", source.name], repo), "stage complexity correction")
    assert_ok(run(["git", "commit", "-m", "test: simplify classifier"], repo), "complexity recovery")


def check_release_ownership(repo: Path) -> None:
    release = repo / "release.sh"
    shutil.copy2(ROOT / "release.sh", release)
    manifest = repo / "Cargo.toml"
    manifest.write_text('[workspace.package]\nversion = "1.0.0-alpha.5"\n')
    source = repo / "crates/sample/src/lib.rs"
    original = source.read_text()
    try:
        source.write_text('fn read() { let _ = std::env::var("PRPL_CACHE_DIR"); }\n')
        rejected = run([str(release), "--dry-run", "--allow-dirty"], repo)
        assert_fail(rejected, "release preflight rejects a misplaced key without an active change")
        if "rust-environment-key" not in rejected.stdout + rejected.stderr:
            raise AssertionError(rejected.stdout + rejected.stderr)
        source.write_text(original)
        checked = run(["tooling/standards/run.sh", "tooling/standards/check.py"], repo)
        assert_ok(checked, "release ownership recovery")
    finally:
        source.write_text(original)
        manifest.unlink()
        release.unlink()


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="prpl-hooks-test-") as td:
        tmp = Path(td)
        repo = init_temp_repo(tmp)

        # 1. Valid commit succeeds
        (repo / "guide.md").write_text("# Guide\nPRPL runs fast on every target.\n", encoding="utf-8")
        assert_ok(run(["git", "add", "guide.md"], repo), "stage clean markdown")
        assert_ok(run(["git", "commit", "-m", "docs: add short guide"], repo), "valid conventional commit")

        check_staged_ownership(repo)
        check_staged_complexity(repo)
        check_release_ownership(repo)
        skill = ".agents/skills/prpl-standards/SKILL.md"
        assert_ok(run(["git", "rm", "--cached", skill], repo), "stage skill removal")
        rejected = run(["git", "commit", "-m", "chore: archive project skill"], repo)
        assert_fail(rejected, "archiving cannot remove mandatory standards")
        if "required project standards skill" not in rejected.stdout + rejected.stderr:
            raise AssertionError(rejected.stdout + rejected.stderr)
        assert_ok(run(["git", "add", skill], repo), "restore skill to index")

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
            assert_ok(run(["gitleaks", "protect", "--staged", "--redact", "--config", ".gitleaks.toml"], repo),
                      "allow exact counter in secret scan")
            changed = run(["git", "commit", "-m", "chore: update bundle"], repo)
            assert_fail(changed, "repinned vendor file needs review")
            assert "Vendor contents changed" in changed.stdout + changed.stderr
            vendor.write_text(bundle)
            assert_ok(run(["git", "add", str(vendor)], repo), "restore pinned bundle")
            assert_ok(run(["git", "commit", "-m", "chore: restore bundle"], repo), "accept restored vendor bundle")

        runtime_src = repo / "crates/prpl-backend-c11/c_src/existing.c"
        runtime_src.parent.mkdir(parents=True)
        runtime_src.write_text("int   value( void ){return 3;}\n")
        assert_ok(run(["git", "add", str(runtime_src)], repo), "stage runtime")
        runtime_src.write_text("int value(void) { return 3; }\n")
        assert_fail(run(["git", "commit", "-m", "fix: change runtime"], repo),
                    "bad staged C11 despite formatted working copy")
        assert_ok(run(["git", "add", str(runtime_src)], repo), "stage formatted runtime")
        assert_ok(run(["git", "commit", "-m", "fix: format runtime"], repo), "formatted runtime")

        # 7. A failed gate preserves files that existed before it started.
        (repo / "junk.tmp").write_text("leftover\n", encoding="utf-8")
        assert_fail(run([str(repo / ".githooks/pre-push")], repo), "pre-push rejects junk artifact")
        assert (repo / "junk.tmp").read_text() == "leftover\n"
        (repo / "junk.tmp").unlink()
        assert_ok(run([str(repo / ".githooks/pre-push")], repo), "pre-push passes on clean repo")

        sibling = repo / "target/review.concurrent"
        sibling.mkdir(parents=True, exist_ok=True)
        (sibling / "active").write_text("active")
        assert_ok(run(["scripts/clean.sh"], repo), "clean own transient files")
        assert (sibling / "active").read_text() == "active"

        # Exercise the source path with a real, small Cargo project and a failing gate.
        (repo / "src").mkdir()
        (repo / "src/lib.rs").write_text("#[test]\nfn works() {}\n")
        (repo / "Cargo.toml").write_text(
            '[package]\nname = "hook_fixture"\nversion = "0.1.0"\nedition = "2024"\n'
        )
        taskfile = repo / "Taskfile.yml"
        taskfile.write_text("version: '3'\n")
        runner = repo / "runner"
        runner.write_text('#!/bin/sh\ntest "$3" = verify-all || exit 2\nexit 19\n')
        runner.chmod(0o755)
        rejected = run([str(repo / ".githooks/pre-push")], repo, {"PRPL_TASK_BIN": str(runner)})
        if rejected.returncode != 19:
            raise AssertionError(f"task runner failure lost: {rejected.stderr}")
        taskfile.unlink()
        runner.unlink()
        runtime = repo / "scripts/verify_runtime_c11.sh"
        runtime.write_text("#!/usr/bin/env bash\necho runtime-checked >&2\n")
        runtime.chmod(0o755)
        gate = repo / "scripts/verify_delivery.sh"
        gate.write_text("#!/usr/bin/env bash\necho delivery-rejected >&2\nexit 23\n")
        gate.chmod(0o755)
        rejected = run([str(repo / ".githooks/pre-push")], repo)
        if rejected.returncode != 23 or "delivery-rejected" not in rejected.stderr:
            raise AssertionError(f"source hook did not propagate failure: {rejected.stderr}")

        gate.write_text("#!/usr/bin/env bash\nexit 0\n")
        formal = repo / "scripts/verify_formal.sh"
        missing = run([str(repo / ".githooks/pre-push")], repo)
        assert_fail(missing, "missing formal gate blocks a source push")
        if formal.name not in missing.stderr:
            raise AssertionError(missing.stderr)
        formal.write_text("exit 23\n")
        failed = run([str(repo / ".githooks/pre-push")], repo)
        if failed.returncode != 23:
            raise AssertionError(f"formal failure lost: {failed.stderr}")
        formal.write_text("exit 0\n")
        assert_ok(run([str(repo / ".githooks/pre-push")], repo), "formal gate recovery")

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
