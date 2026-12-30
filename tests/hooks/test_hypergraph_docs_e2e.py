#!/usr/bin/env python3
"""End-to-end verification for PRPL hypergraph skills and shift-left CLI commands."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MAX_SKILL_TOKENS = 500
SKILLS_DIR = ROOT / "docs" / "skills"

SKILL_REQUIREMENTS: dict[str, tuple[str, ...]] = {
    "prpl-graph": (
        "prpl graph index",
        "prpl graph analyze",
        "[analysis]",
        "pkg.toml",
        "prpl graph migrate",
        "prpl graph export",
        "inspect-snapshot",
        "import",
        ".prplg",
        "prpl graph test-crates",
        "prpl graph mutate",
    ),
    "prpl-testing": (
        "--cached",
        "--vm",
        "C11",
        "LLVM",
        "Cranelift",
        "--no-cache",
        "PRPL_NO_CACHE=1",
    ),
    "prpl-agent-verify-loop": (
        "prpl test --cached",
        "prpl graph analyze",
        "prpl graph test-crates",
    ),
}


def resolve_prpl_bin() -> Path:
    """Return PRPL_BIN or the newest built prpl binary."""
    override = os.environ.get("PRPL_BIN", "").strip()
    if override and Path(override).is_file():
        return Path(override).resolve()
    candidates = [
        ROOT / rel
        for rel in ("target/release/prpl", "target/debug/prpl")
        if (ROOT / rel).is_file()
    ]
    if not candidates:
        raise RuntimeError("prpl binary not found in target/release/prpl or target/debug/prpl")
    return max(candidates, key=lambda p: p.stat().st_mtime).resolve()


def parse_frontmatter(text: str) -> dict[str, str]:
    """Extract top-level YAML frontmatter key/value pairs from a SKILL.md file."""
    match = re.match(r"^---\n(.*?)\n---\n", text, re.DOTALL)
    if not match:
        return {}
    fields: dict[str, str] = {}
    for line in match.group(1).splitlines():
        if ":" in line:
            key, val = line.split(":", 1)
            fields[key.strip()] = val.strip()
    return fields


def run_prpl(
    cli: Path,
    args: list[str],
    cwd: Path,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    """Execute a prpl subcommand and assert exit code 0."""
    full_env = os.environ.copy()
    if env:
        full_env.update(env)
    proc = subprocess.run(
        [str(cli), *args],
        cwd=cwd,
        env=full_env,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"prpl {' '.join(args)} failed (rc={proc.returncode})\n"
            f"stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
        )
    return proc


def parse_json_output(proc: subprocess.CompletedProcess[str], label: str) -> dict:
    """Parse JSON object output from a prpl CLI command."""
    raw = proc.stdout.strip()
    try:
        data = json.loads(raw)
    except json.JSONDecodeError as exc:
        raise AssertionError(f"Expected JSON from {label}, got:\n{raw}") from exc
    if not isinstance(data, dict):
        raise AssertionError(f"Expected JSON object from {label}, got {type(data).__name__}")
    return data


def init_temp_project(cli: Path, root: Path) -> Path:
    """Scaffold a runnable PRPL project inside a temporary directory."""
    run_prpl(cli, ["init", "hello"], cwd=root)
    return root / "hello"


class HypergraphDocsE2ETest(unittest.TestCase):
    """Validate visible skills and execute shift-left hypergraph CLI workflows."""

    cli: Path

    @classmethod
    def setUpClass(cls) -> None:
        cls.cli = resolve_prpl_bin()

    def test_visible_skills_frontmatter_tokens_and_commands(self) -> None:
        """Verify all 3 updated skills satisfy AgentSkills.io, token cap, and CLI coverage."""
        for skill_name, required_tokens in SKILL_REQUIREMENTS.items():
            path = SKILLS_DIR / skill_name / "SKILL.md"
            self.assertTrue(path.is_file(), f"Missing skill file: {path}")
            body = path.read_text(encoding="utf-8")

            fm = parse_frontmatter(body)
            self.assertEqual(fm.get("name"), skill_name, f"Bad frontmatter name in {path}")
            self.assertTrue(fm.get("description"), f"Missing frontmatter description in {path}")

            c4_tokens = len(body) // 4
            ws_tokens = len(body.split())
            self.assertLessEqual(
                c4_tokens,
                MAX_SKILL_TOKENS,
                f"{skill_name} exceeds {MAX_SKILL_TOKENS} chars/4 tokens ({c4_tokens})",
            )
            self.assertLessEqual(
                ws_tokens,
                MAX_SKILL_TOKENS,
                f"{skill_name} exceeds {MAX_SKILL_TOKENS} word tokens ({ws_tokens})",
            )

            for token in required_tokens:
                self.assertIn(token, body, f"{skill_name} missing required text: {token!r}")

    def test_cached_vm_cold_warm_bypass_and_invalidation(self) -> None:
        """Verify prpl test --cached --vm cold run, warm hit, bypass, and edit invalidation."""
        with tempfile.TemporaryDirectory(prefix="prpl-doc-cache-e2e-") as tmp:
            project = init_temp_project(self.cli, Path(tmp))
            test_file = "main_test.prpl"

            cold = parse_json_output(
                run_prpl(self.cli, ["test", "--cached", "--vm", "--json", test_file], cwd=project),
                "cold prpl test --cached",
            )
            self.assertNotEqual(cold.get("cached"), True, "Cold run must execute, not hit cache")
            self.assertTrue((project / ".prpl" / "hypergraph.sqlite").is_file())

            warm = parse_json_output(
                run_prpl(self.cli, ["test", "--cached", "--vm", "--json", test_file], cwd=project),
                "warm prpl test --cached",
            )
            self.assertIs(warm.get("cached"), True, f"Expected cache hit, got: {warm}")
            self.assertIs(warm.get("passed"), True)

            no_cache = parse_json_output(
                run_prpl(
                    self.cli,
                    ["test", "--cached", "--no-cache", "--vm", "--json", test_file],
                    cwd=project,
                ),
                "--no-cache bypass",
            )
            self.assertNotEqual(no_cache.get("cached"), True, "--no-cache must bypass cache")

            env_bypass = parse_json_output(
                run_prpl(
                    self.cli,
                    ["test", "--cached", "--vm", "--json", test_file],
                    cwd=project,
                    env={"PRPL_NO_CACHE": "1"},
                ),
                "PRPL_NO_CACHE=1 bypass",
            )
            self.assertNotEqual(env_bypass.get("cached"), True, "PRPL_NO_CACHE=1 must bypass cache")

            greeting = project / "greeting.prpl"
            greeting.write_text(greeting.read_text(encoding="utf-8") + "\n// cache bust\n", encoding="utf-8")
            invalidated = parse_json_output(
                run_prpl(self.cli, ["test", "--cached", "--vm", "--json", test_file], cwd=project),
                "post-edit prpl test --cached",
            )
            self.assertNotEqual(invalidated.get("cached"), True, "Source edit must invalidate cache")

            rewarmed = parse_json_output(
                run_prpl(self.cli, ["test", "--cached", "--vm", "--json", test_file], cwd=project),
                "re-warmed prpl test --cached",
            )
            self.assertIs(rewarmed.get("cached"), True, "Second run after edit must hit cache")

    def test_graph_index_analyze_migrate_and_snapshot_roundtrip(self) -> None:
        """Verify prpl graph index, analyze, migrate, export, inspect-snapshot, and import."""
        with tempfile.TemporaryDirectory(prefix="prpl-doc-graph-e2e-") as tmp:
            project = init_temp_project(self.cli, Path(tmp))
            db_path = project / ".prpl" / "hypergraph.sqlite"
            snap_path = project / "state.prplg"
            imported_db = project / ".prpl" / "imported.sqlite"

            index_res = parse_json_output(
                run_prpl(self.cli, ["graph", "index", "--db", str(db_path), "--json"], cwd=project),
                "prpl graph index",
            )
            self.assertGreater(index_res.get("scanned", 0), 0, f"Expected scanned files: {index_res}")
            self.assertGreater(index_res.get("updated", 0), 0, f"Expected updated files: {index_res}")

            analyze_res = parse_json_output(
                run_prpl(self.cli, ["graph", "analyze", "--db", str(db_path), "--json"], cwd=project),
                "prpl graph analyze",
            )
            self.assertIn("findings", analyze_res)

            migrate_res = parse_json_output(
                run_prpl(self.cli, ["graph", "migrate", "--db", str(db_path), "--json"], cwd=project),
                "prpl graph migrate",
            )
            self.assertGreaterEqual(migrate_res.get("to_version", 0), 2)

            export_res = parse_json_output(
                run_prpl(
                    self.cli,
                    ["graph", "export", str(snap_path), "--db", str(db_path), "--json"],
                    cwd=project,
                ),
                "prpl graph export",
            )
            self.assertTrue(snap_path.is_file(), "Expected .prplg snapshot file")
            self.assertGreater(export_res.get("node_count", 0), 0, f"Expected exported nodes: {export_res}")
            self.assertTrue(export_res.get("sha256_hex"))

            inspect_res = parse_json_output(
                run_prpl(self.cli, ["graph", "inspect-snapshot", str(snap_path), "--json"], cwd=project),
                "prpl graph inspect-snapshot",
            )
            self.assertEqual(inspect_res.get("sha256_hex"), export_res.get("sha256_hex"))
            self.assertEqual(inspect_res.get("node_count"), export_res.get("node_count"))

            import_res = parse_json_output(
                run_prpl(
                    self.cli,
                    ["graph", "import", str(snap_path), "--db", str(imported_db), "--json"],
                    cwd=project,
                ),
                "prpl graph import",
            )
            self.assertTrue(imported_db.is_file(), "Expected imported hypergraph SQLite file")
            self.assertEqual(import_res.get("sha256_hex"), export_res.get("sha256_hex"))
            self.assertEqual(import_res.get("node_count"), export_res.get("node_count"))


if __name__ == "__main__":
    unittest.main(verbosity=2)
