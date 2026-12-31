#!/usr/bin/env python3
"""Regression tests for P0/P1 orchestration, rendered-command caching, Taskfile seals, and atomic push."""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import release_pipeline
import release_receipts


def resolve_bins() -> tuple[Path, Path]:
    env_task = os.environ.get("PRPL_TASK_BIN", "").strip()
    task_bin = Path(env_task) if env_task else ROOT / "target/bin/prpl-task"
    for cand in (ROOT / "target/debug/prpl", ROOT / "target/release/prpl"):
        if cand.is_file():
            return task_bin, cand
    raise RuntimeError("No prpl binary found under target/debug/prpl or target/release/prpl")


class PrplTaskCacheAndSealTests(unittest.TestCase):
    runner: Path
    cli: Path

    @classmethod
    def setUpClass(cls):
        cls.runner, cls.cli = resolve_bins()

    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.env = dict(os.environ, PRPL_BIN=str(self.cli))
        self.env.pop("PRPL_NO_CACHE", None)

    def run_task(self, *args: str, env_extra: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        env = dict(self.env)
        if env_extra:
            env.update(env_extra)
        return subprocess.run(
            [str(self.runner), *args],
            cwd=self.work,
            env=env,
            text=True,
            capture_output=True,
            timeout=30,
        )

    def test_c1_referenced_var_invalidates_and_unrelated_var_stays_cached(self):
        (self.work / "src.txt").write_text("stable\n", encoding="utf-8")
        for method in ("checksum", "hypergraph"):
            out_file = self.work / f"out_{method}.txt"
            log_file = self.work / f"runs_{method}.log"
            (self.work / "Taskfile.yml").write_text(
                "version: '3'\n"
                "vars:\n"
                "  TAG: v1\n"
                "  UNRELATED: commit_aaa\n"
                "tasks:\n"
                f"  build_{method}:\n"
                f"    method: {method}\n"
                "    sources: [src.txt]\n"
                f"    generates: [{out_file.name}]\n"
                f"    cmds:\n"
                f"      - 'echo \"{{{{.TAG}}}}\" > {out_file.name}'\n"
                f"      - 'echo \"{{{{.TAG}}}}\" >> {log_file.name}'\n",
                encoding="utf-8",
            )
            r1 = self.run_task(f"build_{method}")
            self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
            self.assertEqual(out_file.read_text(encoding="utf-8").strip(), "v1")

            # (b) Changing an unreferenced global var must NOT invalidate the cache.
            r_hit = self.run_task(f"build_{method}", "UNRELATED=commit_bbb")
            self.assertEqual(r_hit.returncode, 0, r_hit.stderr + r_hit.stdout)
            self.assertIn(f"[UP-TO-DATE] build_{method}", r_hit.stdout)
            self.assertEqual(log_file.read_text(encoding="utf-8").splitlines(), ["v1"])

            # (a) Changing a referenced var MUST invalidate the cache and re-run.
            r_miss = self.run_task(f"build_{method}", "TAG=v2")
            self.assertEqual(r_miss.returncode, 0, r_miss.stderr + r_miss.stdout)
            self.assertNotIn(f"[UP-TO-DATE] build_{method}", r_miss.stdout)
            self.assertEqual(out_file.read_text(encoding="utf-8").strip(), "v2")
            self.assertEqual(log_file.read_text(encoding="utf-8").splitlines(), ["v1", "v2"])

            # (c) Deleting a generates artifact MUST invalidate the cache and re-produce it.
            out_file.unlink()
            r_regen = self.run_task(f"build_{method}", "TAG=v2")
            self.assertEqual(r_regen.returncode, 0, r_regen.stderr + r_regen.stdout)
            self.assertNotIn(f"[UP-TO-DATE] build_{method}", r_regen.stdout)
            self.assertTrue(out_file.is_file())
            self.assertEqual(out_file.read_text(encoding="utf-8").strip(), "v2")
            self.assertEqual(log_file.read_text(encoding="utf-8").splitlines(), ["v1", "v2", "v2"])

    def test_c1_missing_required_sources_never_cache_hits(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  missing_src:\n"
            "    method: hypergraph\n"
            "    sources: [does_not_exist.txt]\n"
            "    cmds: ['echo ran >> missing.log']\n",
            encoding="utf-8",
        )
        r1 = self.run_task("missing_src")
        self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
        r2 = self.run_task("missing_src")
        self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)
        self.assertNotIn("[UP-TO-DATE] missing_src", r2.stdout)
        self.assertEqual(len((self.work / "missing.log").read_text(encoding="utf-8").splitlines()), 2)

    def test_c2_and_c3_taskfile_package_and_candidate_bindings(self):
        tf = (ROOT / "Taskfile.yml").read_text(encoding="utf-8")
        for src in (
            "scripts/package_release.sh",
            "scripts/reproducible_builds.sh",
            "scripts/build_release_cli.sh",
            "scripts/pack_cli_archive.sh",
            "scripts/package_workspace.sh",
            "scripts/release_toolchain.sh",
            "site/ide",
        ):
            self.assertIn(src, tf, f"package sources missing {src}")
        for gen in (
            "target/release/prpl",
            "target/bin/prpl-task",
            "dist/{{.TAG}}/prpl-{{.TAG}}-linux-x86_64.tar.gz",
            "dist/{{.TAG}}/prpl-{{.TAG}}-wasm-bundle.tar.gz",
            "dist/{{.TAG}}/prpl-jq-{{.TAG}}-linux-x86_64.tar.gz",
            "dist/{{.TAG}}/prpl-grep-{{.TAG}}-linux-x86_64.tar.gz",
            "dist/{{.TAG}}/prpl-task-{{.TAG}}-linux-x86_64.tar.gz",
            "dist/{{.TAG}}/SHA256SUMS.txt",
        ):
            self.assertIn(gen, tf, f"package generates missing {gen}")
        for binding in (
            'PRPL_BIN="$PWD/target/release/prpl" bash scripts/verify_wasm_targets.sh',
            'PRPL_BIN="$PWD/target/release/prpl" bash scripts/verify_embedded_qemu.sh',
            'PRPL_BIN="$PWD/target/release/prpl" python3 -B scripts/verify_agent_skills.py',
            'PRPL_BIN="$PWD/target/release/prpl" bash scripts/publish_pages.sh --dry-run',
        ):
            self.assertIn(binding, tf, f"Taskfile missing candidate binding: {binding}")

    def test_p0_qualification_seal_pre_push_and_atomic_push(self):
        repo = self.work / "repo"
        repo.mkdir()
        home = self.work / "home"
        home.mkdir()
        hook_env = dict(os.environ, HOME=str(home))

        def git(*args: str) -> subprocess.CompletedProcess[str]:
            return subprocess.run(["git", *args], cwd=repo, env=hook_env, text=True, capture_output=True, check=True)

        git("init", "-q")
        git("config", "user.email", "test@prpl.dev")
        git("config", "user.name", "PRPL Test")
        shutil.copytree(ROOT / ".githooks", repo / ".githooks")
        (repo / "scripts").mkdir()
        for name in ("release_receipts.py", "release_toolchain.sh", "release_tags.sh"):
            shutil.copy2(ROOT / "scripts" / name, repo / "scripts" / name)
        (repo / ".githooks/pre-push").chmod(0o755)
        (repo / ".gitignore").write_text("target/\n")
        (repo / "Cargo.toml").write_text('[package]\nname = "seal_fixture"\nversion = "0.1.0"\nedition = "2024"\n')
        (repo / "Taskfile.yml").write_text("version: '3'\n")
        (repo / "VERSION").write_text("0.1.0\n")
        git("add", "-A")
        git("commit", "-q", "-m", "chore: initial fixture")
        head = git("rev-parse", "HEAD").stdout.strip()

        candidate = repo / "target/release/prpl"
        candidate.parent.mkdir(parents=True)
        candidate.write_bytes(b"candidate-v1")
        candidate.chmod(0o755)

        runner = self.work / "fake-runner"
        marker = self.work / "runner.invoked"
        runner.write_text(f"#!/bin/sh\necho ran >> '{marker}'\nexit 0\n")
        runner.chmod(0o755)
        hook_env["PRPL_TASK_BIN"] = str(runner)
        stdin_ref = f"refs/heads/main {head} refs/heads/main {'0' * 40}\n"

        # 1. Without a seal, pre-push falls back to verify-all and then writes a seal.
        r_unsealed = subprocess.run(
            [str(repo / ".githooks/pre-push"), "origin", "https://example.invalid/repo.git"],
            cwd=repo,
            env=hook_env,
            input=stdin_ref,
            text=True,
            capture_output=True,
        )
        self.assertEqual(r_unsealed.returncode, 0, r_unsealed.stderr + r_unsealed.stdout)
        self.assertEqual(len(marker.read_text(encoding="utf-8").splitlines()), 1)

        # 2. Second push of the exact same commit + candidate uses the seal and skips verify-all.
        r_sealed = subprocess.run(
            [str(repo / ".githooks/pre-push"), "origin", "https://example.invalid/repo.git"],
            cwd=repo,
            env=hook_env,
            input=stdin_ref,
            text=True,
            capture_output=True,
        )
        self.assertEqual(r_sealed.returncode, 0, r_sealed.stderr + r_sealed.stdout)
        self.assertIn("authenticated local qualification seal verified", r_sealed.stderr)
        self.assertEqual(len(marker.read_text(encoding="utf-8").splitlines()), 1)

        # 3. Mutating the candidate binary invalidates the seal and forces verify-all again.
        candidate.write_bytes(b"candidate-v2")
        r_mut = subprocess.run(
            [str(repo / ".githooks/pre-push"), "origin", "https://example.invalid/repo.git"],
            cwd=repo,
            env=hook_env,
            input=stdin_ref,
            text=True,
            capture_output=True,
        )
        self.assertEqual(r_mut.returncode, 0, r_mut.stderr + r_mut.stdout)
        self.assertEqual(len(marker.read_text(encoding="utf-8").splitlines()), 2)

        # 4. Atomic push check on release_pipeline.push_release_refs.
        with patch.object(release_pipeline, "run") as mock_run:
            release_pipeline.push_release_refs("v0.9.9", direct=False)
            mock_run.assert_called_once_with(["git", "push", "--atomic", "origin", "main", "v0.9.9"])

    def _read_task_span(self, report_path: Path, task_name: str) -> dict:
        for line in report_path.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            row = json.loads(line)
            if row.get("name") == f"task.{task_name}":
                return row
        self.fail(f"task.{task_name} span not found in {report_path}")

    def test_hermetic_blocks_ambient_env_and_invalidates_declared_env_and_dotenv(self):
        (self.work / "src.txt").write_text("stable\n", encoding="utf-8")
        dotenv_path = self.work / ".env.test"
        for method in ("checksum", "hypergraph"):
            dotenv_path.write_text("FROM_DOTENV=dot1\n", encoding="utf-8")
            out_file = self.work / f"herm_{method}.txt"
            log_file = self.work / f"herm_{method}.log"
            (self.work / "Taskfile.yml").write_text(
                "version: '3'\n"
                "vars:\n"
                "  DECL: d1\n"
                "tasks:\n"
                f"  herm_{method}:\n"
                f"    method: {method}\n"
                "    sources: [src.txt]\n"
                f"    generates: [{out_file.name}]\n"
                f"    dotenv: [{dotenv_path.name}]\n"
                "    env:\n"
                "      DECLARED: '{{.DECL}}'\n"
                "    cmds:\n"
                f"      - 'printf \"%s|%s|%s\\n\" \"${{AUDIT_SWITCH:-UNSET}}\" \"$DECLARED\" \"$FROM_DOTENV\" > {out_file.name}'\n"
                f"      - 'echo run >> {log_file.name}'\n",
                encoding="utf-8",
            )
            r1 = self.run_task(f"herm_{method}", env_extra={"AUDIT_SWITCH": "A"})
            self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
            self.assertEqual(out_file.read_text(encoding="utf-8").strip(), "UNSET|d1|dot1")

            # Ambient AUDIT_SWITCH=B must not leak or invalidate cache.
            r2 = self.run_task(f"herm_{method}", env_extra={"AUDIT_SWITCH": "B"})
            self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)
            self.assertIn(f"[UP-TO-DATE] herm_{method}", r2.stdout)
            self.assertEqual(len(log_file.read_text(encoding="utf-8").splitlines()), 1)

            # Changing declared env: must invalidate cache.
            r3 = self.run_task(f"herm_{method}", "DECL=d2", env_extra={"AUDIT_SWITCH": "B"})
            self.assertEqual(r3.returncode, 0, r3.stderr + r3.stdout)
            self.assertNotIn(f"[UP-TO-DATE] herm_{method}", r3.stdout)
            self.assertEqual(out_file.read_text(encoding="utf-8").strip(), "UNSET|d2|dot1")
            self.assertEqual(len(log_file.read_text(encoding="utf-8").splitlines()), 2)

            # Changing dotenv: file must invalidate cache.
            dotenv_path.write_text("FROM_DOTENV=dot2\n", encoding="utf-8")
            r4 = self.run_task(f"herm_{method}", "DECL=d2", env_extra={"AUDIT_SWITCH": "B"})
            self.assertEqual(r4.returncode, 0, r4.stderr + r4.stdout)
            self.assertNotIn(f"[UP-TO-DATE] herm_{method}", r4.stdout)
            self.assertEqual(out_file.read_text(encoding="utf-8").strip(), "UNSET|d2|dot2")
            self.assertEqual(len(log_file.read_text(encoding="utf-8").splitlines()), 3)

    def test_non_hermetic_always_reexecutes_and_emits_unknown_evidence(self):
        (self.work / "src.txt").write_text("stable\n", encoding="utf-8")
        out_file = self.work / "nonherm.txt"
        log_file = self.work / "nonherm.log"
        report_file = self.work / "nonherm.jsonl"
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  nonherm:\n"
            "    hermetic: false\n"
            "    method: checksum\n"
            "    sources: [src.txt]\n"
            f"    generates: [{out_file.name}]\n"
            "    cmds:\n"
            f"      - 'printf \"%s\\n\" \"${{AUDIT_SWITCH:-UNSET}}\" > {out_file.name}'\n"
            f"      - 'echo run >> {log_file.name}'\n",
            encoding="utf-8",
        )
        r1 = self.run_task("--report", str(report_file), "nonherm", env_extra={"AUDIT_SWITCH": "A"})
        self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
        self.assertEqual(out_file.read_text(encoding="utf-8").strip(), "A")
        span = self._read_task_span(report_file, "nonherm")
        self.assertEqual(span["attributes"]["evidence"], "unknown")
        self.assertEqual(span["attributes"]["cache_reason"], "uncacheable_non_hermetic")

        # Must not write cache or receipt files, and must always re-execute.
        self.assertFalse((self.work / ".task/receipts").exists())
        self.assertFalse((self.work / ".task/checksum").exists())
        r2 = self.run_task("nonherm", env_extra={"AUDIT_SWITCH": "A"})
        self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)
        self.assertNotIn("[UP-TO-DATE] nonherm", r2.stdout)
        self.assertEqual(len(log_file.read_text(encoding="utf-8").splitlines()), 2)

    def test_glob_sources_and_sources_changed_vs_receipt_tampered(self):
        (self.work / "src").mkdir()
        (self.work / "src/a.txt").write_text("alpha\n", encoding="utf-8")
        (self.work / "nested/deep").mkdir(parents=True)
        (self.work / "nested/deep/b.txt").write_text("beta\n", encoding="utf-8")
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  glob_build:\n"
            "    method: checksum\n"
            "    sources:\n"
            "      - 'src/*.txt'\n"
            "      - 'nested/**/*.txt'\n"
            "    generates:\n"
            "      - 'out/*.txt'\n"
            "    cmds:\n"
            "      - 'mkdir -p out && cat src/a.txt nested/deep/b.txt > out/combined.txt'\n",
            encoding="utf-8",
        )
        r1 = self.run_task("glob_build")
        self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
        r2 = self.run_task("glob_build")
        self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)
        self.assertIn("[UP-TO-DATE] glob_build", r2.stdout)

        # Normal source edit must report sources_changed, NOT receipt_tampered.
        (self.work / "nested/deep/b.txt").write_text("beta_v2\n", encoding="utf-8")
        rep_edit = self.work / "edit.jsonl"
        r3 = self.run_task("--report", str(rep_edit), "glob_build")
        self.assertEqual(r3.returncode, 0, r3.stderr + r3.stdout)
        self.assertNotIn("[UP-TO-DATE] glob_build", r3.stdout)
        span_edit = self._read_task_span(rep_edit, "glob_build")
        self.assertEqual(span_edit["attributes"]["cache_reason"], "sources_changed")

        # Corrupted receipt must report receipt_tampered.
        receipt_files = list((self.work / ".task/receipts").glob("*.json"))
        self.assertEqual(len(receipt_files), 1)
        receipt_files[0].write_text('{"tampered":true}\n', encoding="utf-8")
        rep_tamp = self.work / "tamp.jsonl"
        r4 = self.run_task("--report", str(rep_tamp), "glob_build")
        self.assertEqual(r4.returncode, 0, r4.stderr + r4.stdout)
        span_tamp = self._read_task_span(rep_tamp, "glob_build")
        self.assertEqual(span_tamp["attributes"]["cache_reason"], "receipt_tampered")

    def test_standalone_ui_templates_cli_args_and_live_parallel_streaming(self):
        ui_out = self.work / "dash.html"
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "vars:\n"
            "  EMPTY: ''\n"
            "  WORD: 'hello'\n"
            "  MODE: 'prod'\n"
            "tasks:\n"
            "  tmpl:\n"
            "    silent: true\n"
            "    cmds:\n"
            "      - 'printf \"%s|%s|%s|%s\\n\" \"{{default \"fb\" .EMPTY}}\" \"{{upper .WORD}}\" \"{{if eq .MODE \"prod\"}}P{{else}}D{{end}}\" \"{{.CLI_ARGS}}\"'\n"
            "  fast:\n"
            "    silent: true\n"
            "    cmds:\n"
            "      - 'echo FAST_NOW'\n"
            "  slow:\n"
            "    silent: true\n"
            "    cmds:\n"
            "      - 'sleep 0.5 && echo SLOW_LATER'\n",
            encoding="utf-8",
        )
        r_ui = self.run_task("--ui", str(ui_out), "tmpl", "--", "--flag", "val")
        self.assertEqual(r_ui.returncode, 0, r_ui.stderr + r_ui.stdout)
        self.assertIn("fb|HELLO|P|--flag val", r_ui.stdout)
        html = ui_out.read_text(encoding="utf-8")
        self.assertIn("<!doctype html>", html)
        self.assertIn("--bg:#242424;", html)
        self.assertIn("tmpl", html)

        # Live parallel streaming: [fast] line must arrive before slow finishes.
        import time as _time
        t0 = _time.monotonic()
        lines: list[str] = []
        fast_seen_at: float | None = None
        with subprocess.Popen(
            [str(self.runner), "-p", "fast", "slow"],
            cwd=self.work,
            env=self.env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        ) as proc:
            assert proc.stdout is not None
            for line in proc.stdout:
                lines.append(line)
                if "[fast]" in line and "FAST_NOW" in line and fast_seen_at is None:
                    fast_seen_at = _time.monotonic() - t0
            rc = proc.wait(timeout=15)
        total_dt = _time.monotonic() - t0
        self.assertEqual(rc, 0, "".join(lines))
        self.assertIsNotNone(fast_seen_at, "".join(lines))
        self.assertLess(fast_seen_at, total_dt - 0.15, f"fast output was buffered ({fast_seen_at:.3f}s vs total {total_dt:.3f}s)")
        joined = "".join(lines)
        self.assertIn("[fast] FAST_NOW", joined)
        self.assertIn("[slow] SLOW_LATER", joined)


if __name__ == "__main__":
    PrplTaskCacheAndSealTests.runner, PrplTaskCacheAndSealTests.cli = resolve_bins()
    unittest.main()
