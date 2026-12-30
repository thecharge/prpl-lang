#!/usr/bin/env python3
"""Unit and regression tests for release_pipeline.py and release_receipts.py."""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import release_pipeline
import release_receipts

VALID_SHA = "a" * 64
CANDIDATE_SHA = "b" * 64


def make_valid_receipt(task: str, *, cold: bool = False, candidate_sha: str | None = None) -> dict:
    evidence = "proved" if task in release_pipeline.REQUIRED_PROVED_GATES else "tested"
    rec = {
        "task": task,
        "evidence": evidence,
        "required_evidence": evidence,
        "closure_digest": VALID_SHA,
        "verifier_digest": "c" * 64,
        "env_digest": "d" * 64,
        "toolchain_digest": "e" * 64,
        "output_sha256": "f" * 64,
        "exit_code": 0,
        "status": "passed",
    }
    if cold:
        rec["cache_reason"] = "cold_no_cache"
    if candidate_sha is not None:
        rec["compiler_sha256"] = candidate_sha
    return rec


def make_full_receipts(*, cold: bool = False, candidate_sha: str | None = None) -> list[dict]:
    return [
        make_valid_receipt(task, cold=cold, candidate_sha=candidate_sha)
        for task in sorted(release_pipeline.MANDATORY_GATES)
    ]


class ReleasePipelineEvidenceTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def test_audit_synthetic_attacks_all_rejected(self):
        base = {
            "task": "gate-formal",
            "evidence": "tested",
            "required_evidence": "tested",
            "closure_digest": "x",
            "verifier_digest": "x",
            "env_digest": "x",
            "toolchain_digest": "x",
        }
        attacks = {
            "missing_gates": ([dict(base, task="arbitrary-task")], False),
            "downgrade_formal": ([dict(base)], False),
            "fake_proved": ([dict(base, evidence="proved", required_evidence="proved")], False),
            "cold_no_reason": ([dict(base, task="arbitrary-task")], True),
            "failed_exit": (
                [dict(base, task="gate-standards", evidence="proved", required_evidence="proved", exit_code=13, status="failed")],
                False,
            ),
        }
        for name, (payload, cold) in attacks.items():
            errors = release_pipeline.verify_evidence_receipts(payload, cold=cold)
            self.assertTrue(errors, f"Attack {name} was unexpectedly accepted")

        downgrade_errs = release_pipeline.verify_evidence_receipts(attacks["downgrade_formal"][0])
        self.assertTrue(any("cannot downgrade policy 'proved'" in e for e in downgrade_errs), downgrade_errs)
        cold_errs = release_pipeline.verify_evidence_receipts(attacks["cold_no_reason"][0], cold=True)
        self.assertTrue(any("explicit non-empty cache_reason" in e for e in cold_errs), cold_errs)
        fail_errs = release_pipeline.verify_evidence_receipts(attacks["failed_exit"][0])
        self.assertTrue(any("exit_code" in e for e in fail_errs), fail_errs)
        self.assertTrue(any("non-passing status 'failed'" in e for e in fail_errs), fail_errs)

    def test_load_receipts_file_parses_jsonl_and_json(self):
        simple_jsonl = self.work / "simple.jsonl"
        simple_jsonl.write_text('{"a":1}\n{"b":2}\n', encoding="utf-8")
        self.assertEqual(release_pipeline.load_receipts_file(simple_jsonl), [{"a": 1}, {"b": 2}])

        full = make_full_receipts(cold=True, candidate_sha=CANDIDATE_SHA)
        multi_jsonl = self.work / "full.jsonl"
        multi_jsonl.write_text("\n".join(json.dumps(r) for r in full) + "\n", encoding="utf-8")
        self.assertEqual(len(release_pipeline.load_receipts_file(multi_jsonl)), len(full))

        arr_json = self.work / "full.json"
        arr_json.write_text(json.dumps(full), encoding="utf-8")
        self.assertEqual(len(release_pipeline.load_receipts_file(arr_json)), len(full))

        wrapped_json = self.work / "wrapped.json"
        wrapped_json.write_text(json.dumps({"receipts": full}), encoding="utf-8")
        self.assertEqual(len(release_pipeline.load_receipts_file(wrapped_json)), len(full))

        otel_jsonl = self.work / "otel.jsonl"
        otel_rows = [
            {"name": "prpl-task", "attributes": {"task_status": "ok"}},
            {"name": "task.gate-formal", "attributes": make_valid_receipt("gate-formal")},
        ]
        otel_jsonl.write_text("\n".join(json.dumps(r) for r in otel_rows) + "\n", encoding="utf-8")
        loaded_otel = release_pipeline.load_receipts_file(otel_jsonl)
        self.assertEqual(len(loaded_otel), 1)
        self.assertEqual(loaded_otel[0]["task"], "gate-formal")

    def test_valid_full_evidence_passes_and_mutations_fail(self):
        full = make_full_receipts(cold=True, candidate_sha=CANDIDATE_SHA)
        self.assertEqual(
            release_pipeline.verify_evidence_receipts(full, cold=True, candidate_sha256=CANDIDATE_SHA),
            [],
        )
        self.assertIn("gate-agent-skills", release_pipeline.MANDATORY_GATES)
        self.assertIn("gate-perf", release_pipeline.MANDATORY_GATES)

        # Missing single mandatory gate fails.
        for omitted in ("gate-agent-skills", "gate-perf"):
            subset = [r for r in full if r["task"] != omitted]
            errs = release_pipeline.verify_evidence_receipts(subset, cold=True, candidate_sha256=CANDIDATE_SHA)
            self.assertTrue(any(f"{omitted}: missing mandatory gate receipt" in e for e in errs), errs)

        # Duplicate gate fails.
        dup = list(full) + [dict(full[0])]
        errs = release_pipeline.verify_evidence_receipts(dup, cold=True, candidate_sha256=CANDIDATE_SHA)
        self.assertTrue(any("duplicate gate receipt" in e for e in errs), errs)

        # Malformed entry fails.
        malformed = list(full) + ["not-a-dict"]
        errs = release_pipeline.verify_evidence_receipts(malformed, cold=True, candidate_sha256=CANDIDATE_SHA)
        self.assertTrue(any("malformed receipt record" in e for e in errs), errs)

    def test_digest_candidate_status_and_cold_controls(self):
        full = make_full_receipts(cold=True, candidate_sha=CANDIDATE_SHA)

        # Fake digest fails.
        bad_digest = [dict(r) for r in full]
        bad_digest[0]["output_sha256"] = "x"
        errs = release_pipeline.verify_evidence_receipts(bad_digest, cold=True, candidate_sha256=CANDIDATE_SHA)
        self.assertTrue(any("invalid sha256 digest for 'output_sha256'" in e for e in errs), errs)

        # Candidate mismatch fails.
        bad_cand = [dict(r) for r in full]
        bad_cand[0]["compiler_sha256"] = "1" * 64
        errs = release_pipeline.verify_evidence_receipts(bad_cand, cold=True, candidate_sha256=CANDIDATE_SHA)
        self.assertTrue(any("does not match candidate" in e for e in errs), errs)

        # Failed status / non-zero exit_code dominates proved evidence.
        for bad_status in ("failed", "error", "timeout"):
            bad_st = [dict(r) for r in full]
            bad_st[0]["status"] = bad_status
            errs = release_pipeline.verify_evidence_receipts(bad_st, cold=True, candidate_sha256=CANDIDATE_SHA)
            self.assertTrue(any(f"non-passing status '{bad_status}'" in e for e in errs), errs)

        # Cold mode rejects missing cache_reason and cache hits.
        no_reason = [dict(r) for r in full]
        no_reason[0].pop("cache_reason", None)
        errs = release_pipeline.verify_evidence_receipts(no_reason, cold=True, candidate_sha256=CANDIDATE_SHA)
        self.assertTrue(any("explicit non-empty cache_reason" in e for e in errs), errs)

        hit_reason = [dict(r) for r in full]
        hit_reason[0]["cache_reason"] = "hypergraph_hit"
        errs = release_pipeline.verify_evidence_receipts(hit_reason, cold=True, candidate_sha256=CANDIDATE_SHA)
        self.assertTrue(any("cold mode forbids cache reuse" in e for e in errs), errs)

    def test_main_runs_prepare_before_verifying_empty_cold_store(self):
        receipts_path = self.work / "cold-receipts.jsonl"
        events: list[str] = []
        plan = {
            "gates_passed": True,
            "gate_violations": 0,
            "dirty_tasks": ["gate-formal"],
            "cached_tasks": [],
            "gate_plans": [{"task": "gate-formal", "status": "dirty", "closure_digest": VALID_SHA}],
            "requires_package_rebuild": False,
            "requires_site_rebuild": False,
            "requires_zenodo_publish": False,
            "ready_to_release": False,
        }

        def fake_prepare(_args, _prpl, _plan, _tag, cold=False):
            events.append(f"prepare:cold={cold}")
            self.assertFalse(receipts_path.exists())
            rows = make_full_receipts(cold=cold, candidate_sha=CANDIDATE_SHA)
            receipts_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")

        def fake_publish(_args, _prpl, _plan, _tag):
            events.append("publish")

        with (
            patch.object(release_pipeline, "run"),
            patch.object(release_pipeline, "read_version", return_value="0.9.9"),
            patch.object(release_pipeline, "resolve_prpl_bin", return_value="/fake/prpl"),
            patch.object(release_pipeline, "query_release_plan", return_value=plan),
            patch.object(release_pipeline, "prepare_artifacts", side_effect=fake_prepare),
            patch.object(release_pipeline, "_candidate_sha256", return_value=CANDIDATE_SHA),
            patch.object(release_pipeline, "publish_artifacts", side_effect=fake_publish),
        ):
            rc = release_pipeline.main(["--cold", "--receipts", str(receipts_path)])
        self.assertEqual(rc, 0)
        self.assertEqual(events, ["prepare:cold=True", "publish"])

        # Negative control: incomplete receipts after prepare block publish.
        bad_path = self.work / "bad-cold.jsonl"
        published: list[str] = []

        def fake_bad_prepare(_args, _prpl, _plan, _tag, cold=False):
            bad_path.write_text(json.dumps(make_valid_receipt("gate-formal", cold=cold)) + "\n", encoding="utf-8")

        with (
            patch.object(release_pipeline, "run"),
            patch.object(release_pipeline, "read_version", return_value="0.9.9"),
            patch.object(release_pipeline, "resolve_prpl_bin", return_value="/fake/prpl"),
            patch.object(release_pipeline, "query_release_plan", return_value=plan),
            patch.object(release_pipeline, "prepare_artifacts", side_effect=fake_bad_prepare),
            patch.object(release_pipeline, "_candidate_sha256", return_value=CANDIDATE_SHA),
            patch.object(release_pipeline, "publish_artifacts", side_effect=lambda *a: published.append("pub")),
        ):
            with self.assertRaises(SystemExit):
                release_pipeline.main(["--cold", "--receipts", str(bad_path)])
        self.assertEqual(published, [])

    def test_main_warm_flow_accepts_cached_up_to_date_receipts(self):
        receipts_path = self.work / "warm-receipts.jsonl"
        events: list[str] = []
        plan = {
            "gates_passed": True,
            "gate_violations": 0,
            "dirty_tasks": [],
            "cached_tasks": ["gate-formal"],
            "gate_plans": [{"task": "gate-formal", "status": "cached", "closure_digest": VALID_SHA}],
            "requires_package_rebuild": False,
            "requires_site_rebuild": False,
            "requires_zenodo_publish": False,
            "ready_to_release": True,
        }

        def fake_prepare(_args, _prpl, _plan, _tag, cold=False):
            events.append(f"prepare:cold={cold}")
            rows = make_full_receipts(cold=False, candidate_sha=CANDIDATE_SHA)
            rows[0]["status"] = "up-to-date"
            rows[0]["cache_reason"] = "hypergraph_hit"
            receipts_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")

        with (
            patch.object(release_pipeline, "run"),
            patch.object(release_pipeline, "read_version", return_value="0.9.9"),
            patch.object(release_pipeline, "resolve_prpl_bin", return_value="/fake/prpl"),
            patch.object(release_pipeline, "query_release_plan", return_value=plan),
            patch.object(release_pipeline, "prepare_artifacts", side_effect=fake_prepare),
            patch.object(release_pipeline, "_candidate_sha256", return_value=CANDIDATE_SHA),
            patch.object(release_pipeline, "publish_artifacts", side_effect=lambda *a: events.append("publish")),
        ):
            rc = release_pipeline.main(["--receipts", str(receipts_path)])
        self.assertEqual(rc, 0)
        self.assertEqual(events, ["prepare:cold=False", "publish"])


class ReleaseReceiptsSealBindingTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.repo = self.work / "repo"
        self.repo.mkdir()
        self.home = self.work / "home"
        self.home.mkdir()
        self.env = dict(os.environ, HOME=str(self.home))

    def _init_repo(self) -> tuple[str, Path]:
        def git(*args: str) -> str:
            proc = subprocess.run(
                ["git", *args],
                cwd=self.repo,
                env=self.env,
                text=True,
                capture_output=True,
                check=True,
            )
            return proc.stdout.strip()

        git("init", "-q")
        git("config", "user.email", "test@prpl.dev")
        git("config", "user.name", "PRPL Test")
        (self.repo / ".gitignore").write_text("target/\n", encoding="utf-8")
        (self.repo / "VERSION").write_text("0.9.9\n", encoding="utf-8")
        git("add", "-A")
        git("commit", "-q", "-m", "chore: fixture")
        head = git("rev-parse", "HEAD")
        candidate = self.repo / "target" / "release" / "prpl"
        candidate.parent.mkdir(parents=True)
        candidate.write_bytes(b"candidate-binary-v1")
        return head, candidate

    def test_evidence_root_is_deterministic_and_order_independent(self):
        rows = make_full_receipts(cold=True, candidate_sha=CANDIDATE_SHA)
        root_a, count_a = release_receipts.compute_evidence_root(rows)
        root_b, count_b = release_receipts.compute_evidence_root(list(reversed(rows)))
        self.assertEqual(root_a, root_b)
        self.assertEqual(count_a, len(rows))
        self.assertEqual(count_b, len(rows))
        self.assertRegex(root_a, r"^[0-9a-f]{64}$")

    def test_seal_binds_evidence_root_and_rejects_receipt_tampering(self):
        head, candidate = self._init_repo()
        receipts_file = self.repo / "target" / "delivery" / "release-receipts.jsonl"
        receipts_file.parent.mkdir(parents=True)
        rows = make_full_receipts(cold=True, candidate_sha=CANDIDATE_SHA)
        receipts_file.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")

        seal_cmd = [
            "python3",
            "-B",
            str(ROOT / "scripts" / "release_receipts.py"),
            "seal",
            "--root",
            str(self.repo),
            "--commit",
            head,
            "--candidate",
            str(candidate),
            "--receipts",
            str(receipts_file),
        ]
        verify_cmd = [
            "python3",
            "-B",
            str(ROOT / "scripts" / "release_receipts.py"),
            "verify",
            "--root",
            str(self.repo),
            "--commit",
            head,
            "--candidate",
            str(candidate),
        ]
        r_seal = subprocess.run(seal_cmd, cwd=self.repo, env=self.env, text=True, capture_output=True)
        self.assertEqual(r_seal.returncode, 0, r_seal.stderr + r_seal.stdout)

        seal_path = self.repo / "target" / "qualification" / "prepush-seal.json"
        seal_doc = json.loads(seal_path.read_text(encoding="utf-8"))
        expected_root, expected_count = release_receipts.compute_evidence_root(rows)
        self.assertEqual(seal_doc["payload"]["evidence_root_sha256"], expected_root)
        self.assertEqual(seal_doc["payload"]["evidence_gate_count"], expected_count)

        # Verify succeeds with default discovery (compatible with .githooks/pre-push).
        r_verify = subprocess.run(verify_cmd, cwd=self.repo, env=self.env, text=True, capture_output=True)
        self.assertEqual(r_verify.returncode, 0, r_verify.stderr + r_verify.stdout)

        # Tampering with a receipt invalidates the seal!
        tampered = list(rows)
        tampered[0] = dict(tampered[0], status="failed")
        receipts_file.write_text("\n".join(json.dumps(r) for r in tampered) + "\n", encoding="utf-8")
        r_bad = subprocess.run(verify_cmd, cwd=self.repo, env=self.env, text=True, capture_output=True)
        self.assertNotEqual(r_bad.returncode, 0, "Tampered evidence receipts must invalidate qualification seal")

    def test_seal_without_receipts_stays_backward_compatible(self):
        head, candidate = self._init_repo()
        for action in ("seal", "verify"):
            res = subprocess.run(
                [
                    "python3",
                    "-B",
                    str(ROOT / "scripts" / "release_receipts.py"),
                    action,
                    "--root",
                    str(self.repo),
                    "--commit",
                    head,
                    "--candidate",
                    str(candidate),
                ],
                cwd=self.repo,
                env=self.env,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        seal_doc = json.loads((self.repo / "target" / "qualification" / "prepush-seal.json").read_text(encoding="utf-8"))
        self.assertEqual(seal_doc["payload"]["evidence_root_sha256"], release_receipts.EMPTY_EVIDENCE_ROOT)
        self.assertEqual(seal_doc["payload"]["evidence_gate_count"], 0)


class ReleaseControlPlaneAcceptanceTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.repo = self.work / "repo"
        self.repo.mkdir()
        self.home = self.work / "home"
        self.home.mkdir()
        self.env = dict(os.environ, HOME=str(self.home))

    def _init_repo(self) -> tuple[str, Path, str]:
        def git(*args: str) -> str:
            proc = subprocess.run(
                ["git", *args],
                cwd=self.repo,
                env=self.env,
                text=True,
                capture_output=True,
                check=True,
            )
            return proc.stdout.strip()

        git("init", "-q")
        git("config", "user.email", "test@prpl.dev")
        git("config", "user.name", "PRPL Test")
        (self.repo / ".gitignore").write_text("target/\n", encoding="utf-8")
        (self.repo / "VERSION").write_text("0.9.9\n", encoding="utf-8")
        git("add", "-A")
        git("commit", "-q", "-m", "chore: acceptance fixture")
        head = git("rev-parse", "HEAD")
        candidate = self.repo / "target" / "release" / "prpl"
        candidate.parent.mkdir(parents=True)
        candidate.write_bytes(b"candidate-binary-acceptance")
        return head, candidate, release_receipts.digest(candidate)

    def _ok_target(self, target: str) -> dict:
        digest = release_receipts.fingerprint({"target": target, "ok": True})
        return {"status": "passed", "exit_code": 0, "artifact_sha256": digest}

    def _seal_and_verify(self, head: str, candidate: Path, receipts_path: Path) -> dict:
        for action in ("seal", "verify"):
            res = subprocess.run(
                [
                    "python3",
                    "-B",
                    str(ROOT / "scripts" / "release_receipts.py"),
                    action,
                    "--root",
                    str(self.repo),
                    "--commit",
                    head,
                    "--candidate",
                    str(candidate),
                    "--receipts",
                    str(receipts_path),
                ],
                cwd=self.repo,
                env=self.env,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        return json.loads((self.repo / "target" / "qualification" / "prepush-seal.json").read_text(encoding="utf-8"))

    def test_acceptance_1_cold_release_empty_store_all_gates_and_targets(self):
        head, candidate, cand_sha = self._init_repo()
        store_path = self.repo / "target" / "delivery" / "targets.json"
        receipts_path = self.repo / "target" / "delivery" / "release-receipts.jsonl"
        built_targets: list[str] = []

        def build_target(target: str) -> dict:
            built_targets.append(target)
            return self._ok_target(target)

        self.assertFalse(store_path.exists())
        self.assertFalse(receipts_path.exists())
        collected = release_pipeline.collect_target_artifacts(cand_sha, store_path, build_target, cold=True)
        self.assertEqual(built_targets, list(release_pipeline.RELEASE_TARGETS))
        self.assertEqual(set(collected), set(release_pipeline.RELEASE_TARGETS))

        rows = make_full_receipts(cold=True, candidate_sha=cand_sha)
        receipts_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
        verified = release_pipeline.enforce_release_receipts(str(receipts_path), cold=True, candidate_sha256=cand_sha)
        self.assertEqual(len(verified), len(release_pipeline.MANDATORY_GATES))

        seal_doc = self._seal_and_verify(head, candidate, receipts_path)
        self.assertEqual(seal_doc["payload"]["evidence_gate_count"], len(release_pipeline.MANDATORY_GATES))
        self.assertEqual(seal_doc["payload"]["candidate_sha256"], cand_sha)

    def test_acceptance_2_warm_hotfix_reuses_clean_targets_and_gates(self):
        head, candidate, cand_sha = self._init_repo()
        store_path = self.repo / "target" / "delivery" / "targets.json"
        receipts_path = self.repo / "target" / "delivery" / "release-receipts.jsonl"

        # Seed all 5 targets from an earlier run, then mark only linux-x86_64 dirty.
        release_pipeline.collect_target_artifacts(cand_sha, store_path, self._ok_target, cold=True)
        stored = json.loads(store_path.read_text(encoding="utf-8"))
        stored["linux-x86_64"]["candidate_sha256"] = "0" * 64
        store_path.write_text(json.dumps(stored), encoding="utf-8")

        rebuilt: list[str] = []

        def build_dirty(target: str) -> dict:
            rebuilt.append(target)
            return self._ok_target(target)

        collected = release_pipeline.collect_target_artifacts(cand_sha, store_path, build_dirty, cold=False)
        self.assertEqual(rebuilt, ["linux-x86_64"])
        self.assertEqual(set(collected), set(release_pipeline.RELEASE_TARGETS))

        rows = make_full_receipts(cold=False, candidate_sha=cand_sha)
        for row in rows:
            if row["task"] != "gate-standards":
                row["status"] = "up-to-date"
                row["cache_reason"] = "hypergraph_hit"
        receipts_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
        release_pipeline.enforce_release_receipts(str(receipts_path), cold=False, candidate_sha256=cand_sha)
        seal_doc = self._seal_and_verify(head, candidate, receipts_path)
        self.assertEqual(seal_doc["payload"]["evidence_gate_count"], len(release_pipeline.MANDATORY_GATES))

    def test_acceptance_3_single_failed_platform_recovery_without_rebuilding_other_four(self):
        head, candidate, cand_sha = self._init_repo()
        store_path = self.repo / "target" / "delivery" / "targets.json"
        receipts_path = self.repo / "target" / "delivery" / "release-receipts.jsonl"

        attempt1_builds: list[str] = []

        def build_attempt1(target: str) -> dict:
            attempt1_builds.append(target)
            if target == "windows-x86_64":
                return {"status": "failed", "exit_code": 1, "artifact_sha256": ""}
            return self._ok_target(target)

        with self.assertRaises(SystemExit) as ctx:
            release_pipeline.collect_target_artifacts(cand_sha, store_path, build_attempt1, cold=True)
        self.assertIn("windows-x86_64", str(ctx.exception))
        self.assertEqual(attempt1_builds, list(release_pipeline.RELEASE_TARGETS))

        # Retry dispatches ONLY windows-x86_64 and imports the 4 already-verified artifacts with 0 rebuilds.
        attempt2_builds: list[str] = []

        def build_attempt2(target: str) -> dict:
            attempt2_builds.append(target)
            return self._ok_target(target)

        collected = release_pipeline.collect_target_artifacts(cand_sha, store_path, build_attempt2, cold=False)
        self.assertEqual(attempt2_builds, ["windows-x86_64"])
        self.assertEqual(set(collected), set(release_pipeline.RELEASE_TARGETS))
        for target in release_pipeline.RELEASE_TARGETS:
            self.assertEqual(collected[target]["candidate_sha256"], cand_sha)
            self.assertEqual(collected[target]["identity_sha256"], release_pipeline.target_identity(cand_sha, target))
            self.assertEqual(collected[target]["status"], "passed")

        rows = make_full_receipts(cold=True, candidate_sha=cand_sha)
        receipts_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
        release_pipeline.enforce_release_receipts(str(receipts_path), cold=True, candidate_sha256=cand_sha)
        seal_doc = self._seal_and_verify(head, candidate, receipts_path)
        self.assertEqual(seal_doc["payload"]["evidence_gate_count"], len(release_pipeline.MANDATORY_GATES))


if __name__ == "__main__":
    unittest.main()
