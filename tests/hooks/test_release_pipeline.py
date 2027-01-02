#!/usr/bin/env python3
"""Unit and regression tests for release_pipeline.py and release_receipts.py."""

from __future__ import annotations

import hashlib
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


def make_valid_receipt(
    task: str,
    *,
    cold: bool = False,
    candidate_sha: str | None = None,
    signed: bool = True,
    auth_key: bytes | None = None,
) -> dict:
    evidence = "proved" if task in release_pipeline.REQUIRED_PROVED_GATES else "tested"
    verifier_sha = hashlib.sha256(f"verifier:{task}".encode("utf-8")).hexdigest()
    output_sha = hashlib.sha256(f"output:{task}".encode("utf-8")).hexdigest()
    rec = {
        "task": task,
        "evidence": evidence,
        "required_evidence": evidence,
        "closure_digest": VALID_SHA,
        "verifier_digest": verifier_sha,
        "env_digest": "d" * 64,
        "toolchain_digest": "e" * 64,
        "output_sha256": output_sha,
        "exit_code": 0,
        "status": "passed",
    }
    if cold:
        rec["cache_reason"] = "cold_no_cache"
    if candidate_sha is not None:
        rec["compiler_sha256"] = candidate_sha
    if signed:
        rec = release_receipts.sign_gate_receipt(rec, auth_mode="local", key=auth_key)
    return rec


def make_full_receipts(
    *,
    cold: bool = False,
    candidate_sha: str | None = None,
    signed: bool = True,
    auth_key: bytes | None = None,
) -> list[dict]:
    return [
        make_valid_receipt(task, cold=cold, candidate_sha=candidate_sha, signed=signed, auth_key=auth_key)
        for task in sorted(release_pipeline.MANDATORY_GATES)
    ]


class ReleasePipelineEvidenceTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.home = self.work / "home"
        self.home.mkdir()
        self.enterContext(patch.dict(os.environ, {"HOME": str(self.home)}))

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
            patch.object(release_pipeline, "enforce_hypergraph_policies", return_value={"passed": True, "decision": "allow"}),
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

    @patch.dict(os.environ, {"PRPL_NO_CACHE": "0"})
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
            rows = make_full_receipts(cold=False, candidate_sha=CANDIDATE_SHA, signed=False)
            rows[0]["status"] = "up-to-date"
            rows[0]["cache_reason"] = "hypergraph_hit"
            rows = [release_receipts.sign_gate_receipt(r, auth_mode="local") for r in rows]
            receipts_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")

        with (
            patch.object(release_pipeline, "run"),
            patch.object(release_pipeline, "read_version", return_value="0.9.9"),
            patch.object(release_pipeline, "resolve_prpl_bin", return_value="/fake/prpl"),
            patch.object(release_pipeline, "query_release_plan", return_value=plan),
            patch.object(release_pipeline, "prepare_artifacts", side_effect=fake_prepare),
            patch.object(release_pipeline, "_candidate_sha256", return_value=CANDIDATE_SHA),
            patch.object(release_pipeline, "enforce_hypergraph_policies", return_value={"passed": True, "decision": "allow"}),
            patch.object(release_pipeline, "publish_artifacts", side_effect=lambda *a: events.append("publish")),
        ):
            rc = release_pipeline.main(["--receipts", str(receipts_path)])
        self.assertEqual(rc, 0)
        self.assertEqual(events, ["prepare:cold=False", "publish"])

    def test_enforce_hypergraph_policies_blocks_on_halt(self):
        halt_json = json.dumps(
            {
                "decision": "halt",
                "passed": False,
                "rules": [{"id": "PERF-001", "decision": "halt", "summary": "gateway_8kib_rps regressed"}],
            }
        )
        fake_halt = subprocess.CompletedProcess(args=["prpl"], returncode=1, stdout=halt_json, stderr="")
        with patch.object(release_pipeline.subprocess, "run", return_value=fake_halt):
            with self.assertRaises(SystemExit) as ctx:
                release_pipeline.enforce_hypergraph_policies("/fake/prpl")
        self.assertIn("PERF-001", str(ctx.exception))

        pass_json = json.dumps({"decision": "allow", "passed": True, "rules": []})
        fake_pass = subprocess.CompletedProcess(args=["prpl"], returncode=0, stdout=pass_json, stderr="")
        with patch.object(release_pipeline.subprocess, "run", return_value=fake_pass):
            report = release_pipeline.enforce_hypergraph_policies("/fake/prpl")
        self.assertTrue(report["passed"])


class ReleaseReceiptsSealBindingTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.repo = self.work / "repo"
        self.repo.mkdir()
        self.home = self.work / "home"
        self.home.mkdir()
        self.env = dict(os.environ, HOME=str(self.home))
        self.enterContext(patch.dict(os.environ, {"HOME": str(self.home)}))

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

    def test_driver_verifies_real_seal_and_rejects_replaced_candidate(self):
        head, candidate = self._init_repo()
        receipts = self.repo / "target/delivery/release-receipts.jsonl"
        receipts.parent.mkdir()
        rows = make_full_receipts(cold=True, candidate_sha=hashlib.sha256(candidate.read_bytes()).hexdigest())
        receipts.write_text("".join(json.dumps(r) + "\n" for r in rows), encoding="utf-8")
        seal = release_receipts.write_qualification_seal(self.repo, head, candidate, receipts_path=receipts)
        original = seal.read_bytes()
        args = ["--verify-seal", "--cold", "--receipts", str(receipts)]
        with patch.object(release_pipeline, "ROOT", self.repo):
            self.assertEqual(release_pipeline.main(args), 0)
            candidate.write_bytes(b"replacement")
            with self.assertRaisesRegex(SystemExit, "compiler_sha256"):
                release_pipeline.main(args)
        self.assertEqual(seal.read_bytes(), original)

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
        self.enterContext(patch.dict(os.environ, {"HOME": str(self.home)}))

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

        rows = make_full_receipts(cold=False, candidate_sha=cand_sha, signed=False)
        for row in rows:
            if row["task"] != "gate-standards":
                row["status"] = "up-to-date"
                row["cache_reason"] = "hypergraph_hit"
        rows = [release_receipts.sign_gate_receipt(r, auth_mode="local") for r in rows]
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

    def test_1_8_1_9_authenticity_clones_unsigned_tampered_and_ed25519(self):
        head, candidate, cand_sha = self._init_repo()

        # 13 synthetic identical-SHA receipts without status/exit_code must fail closed.
        clones = [
            {
                "task": task,
                "evidence": "proved" if task in release_pipeline.REQUIRED_PROVED_GATES else "tested",
                "closure_digest": VALID_SHA,
                "verifier_digest": "c" * 64,
                "env_digest": "d" * 64,
                "toolchain_digest": "e" * 64,
                "output_sha256": "f" * 64,
                "compiler_sha256": cand_sha,
            }
            for task in sorted(release_pipeline.MANDATORY_GATES)
        ]
        clone_errs = release_pipeline.verify_evidence_receipts(clones, candidate_sha256=cand_sha)
        self.assertTrue(any("duplicate verifier_digest" in e for e in clone_errs), clone_errs)
        self.assertTrue(any("missing required receipt field 'exit_code'" in e for e in clone_errs), clone_errs)
        self.assertTrue(any("missing required receipt field 'status'" in e for e in clone_errs), clone_errs)
        self.assertTrue(any("cryptographic receipt authentication failed" in e for e in clone_errs), clone_errs)

        # Unsigned receipts fail closed both in verify_evidence_receipts and in seal!
        unsigned = make_full_receipts(cold=True, candidate_sha=cand_sha, signed=False)
        unsigned_errs = release_pipeline.verify_evidence_receipts(unsigned, cold=True, candidate_sha256=cand_sha)
        self.assertTrue(any("missing cryptographic auth envelope" in e for e in unsigned_errs), unsigned_errs)
        unsigned_file = self.repo / "target" / "delivery" / "unsigned.jsonl"
        unsigned_file.parent.mkdir(parents=True, exist_ok=True)
        unsigned_file.write_text("\n".join(json.dumps(r) for r in unsigned) + "\n", encoding="utf-8")
        res = subprocess.run(
            [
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
                str(unsigned_file),
            ],
            cwd=self.repo,
            env=self.env,
            text=True,
            capture_output=True,
        )
        self.assertNotEqual(res.returncode, 0, "seal must reject unsigned receipts")

        # Tampered local-hmac-sha256 MAC fails closed.
        signed_local = make_full_receipts(cold=True, candidate_sha=cand_sha, signed=True)
        self.assertEqual(
            release_pipeline.verify_evidence_receipts(
                signed_local, cold=True, candidate_sha256=cand_sha, auth_mode="local"
            ),
            [],
        )
        tampered = [dict(r) for r in signed_local]
        tampered[0] = dict(tampered[0], output_sha256="1" * 64)
        tamper_errs = release_pipeline.verify_evidence_receipts(
            tampered, cold=True, candidate_sha256=cand_sha, auth_mode="local"
        )
        self.assertTrue(any("local-hmac-sha256 verification failed" in e for e in tamper_errs), tamper_errs)

        # Portable Ed25519 signing passes with pinned pubkey and rejects tampered signatures.
        priv_path = self.work / "ed25519.key.pem"
        pub_path = self.work / "ed25519.pub.pem"
        subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", str(priv_path)], check=True, capture_output=True)
        subprocess.run(["openssl", "pkey", "-in", str(priv_path), "-pubout", "-out", str(pub_path)], check=True, capture_output=True)
        priv_pem = priv_path.read_bytes()
        pub_pem = pub_path.read_bytes()
        portable = [
            release_receipts.sign_gate_receipt(r, auth_mode="portable", private_key_pem=priv_pem, pubkey_pem=pub_pem)
            for r in unsigned
        ]
        self.assertEqual(
            release_pipeline.verify_evidence_receipts(
                portable, cold=True, candidate_sha256=cand_sha, auth_mode="portable", pinned_pubkey_pem=pub_pem
            ),
            [],
        )
        bad_portable = [dict(r) for r in portable]
        bad_portable[0] = dict(bad_portable[0], closure_digest="9" * 64)
        bad_port_errs = release_pipeline.verify_evidence_receipts(
            bad_portable, cold=True, candidate_sha256=cand_sha, auth_mode="portable", pinned_pubkey_pem=pub_pem
        )
        self.assertTrue(any("ed25519 signature verification failed" in e for e in bad_port_errs), bad_port_errs)

    def test_1_38_zero_tests_rejected_in_receipts(self):
        _, _, cand_sha = self._init_repo()
        rows = make_full_receipts(cold=True, candidate_sha=cand_sha, signed=False)
        rows[0]["tests_executed"] = 0
        signed = [release_receipts.sign_gate_receipt(r, auth_mode="local") for r in rows]
        errs = release_pipeline.verify_evidence_receipts(signed, cold=True, candidate_sha256=cand_sha)
        self.assertTrue(any("zero tests executed" in e for e in errs), errs)
        seal_errs = release_receipts.validate_receipts_for_seal(signed)
        self.assertTrue(any("zero or invalid executed tests" in e for e in seal_errs), seal_errs)

    def test_1_10_tag_identity_and_platform_evidence(self):
        head, _, cand_sha = self._init_repo()
        release_pipeline.ensure_tag("v0.9.9", root=self.repo)
        # Idempotent on same commit.
        release_pipeline.ensure_tag("v0.9.9", root=self.repo)

        # Verify SLSA gitCommit == tag commit passes and mismatches fail closed.
        slsa_path = self.repo / "prpl-v0.9.9.slsa.intoto.jsonl"
        slsa_doc = {
            "predicate": {
                "buildDefinition": {"externalParameters": {"gitCommit": head}},
            }
        }
        slsa_path.write_text(json.dumps(slsa_doc), encoding="utf-8")
        self.assertEqual(release_pipeline.verify_tag_matches_slsa("v0.9.9", slsa_path, root=self.repo), head)

        slsa_doc["predicate"]["buildDefinition"]["externalParameters"]["gitCommit"] = "0" * 40
        slsa_path.write_text(json.dumps(slsa_doc), encoding="utf-8")
        with self.assertRaises(SystemExit):
            release_pipeline.verify_tag_matches_slsa("v0.9.9", slsa_path, root=self.repo)

        # Moving HEAD must NOT silently re-tag v0.9.9 (fail closed!).
        (self.repo / "note.txt").write_text("hotfix\n", encoding="utf-8")
        subprocess.run(["git", "add", "note.txt"], cwd=self.repo, env=self.env, check=True)
        subprocess.run(["git", "commit", "-q", "-m", "fix: post-tag"], cwd=self.repo, env=self.env, check=True)
        with self.assertRaises(SystemExit) as ctx:
            release_pipeline.ensure_tag("v0.9.9", root=self.repo)
        self.assertIn("Immutable release tag", str(ctx.exception))

        # Per-platform *.evidence.json validation in collect_target_artifacts.
        store_path = self.repo / "target" / "delivery" / "targets_evidence.json"
        ev_dir = self.repo / "target" / "delivery" / "evidence"
        ev_dir.mkdir(parents=True, exist_ok=True)

        def build_with_evidence(target: str) -> dict:
            rec = self._ok_target(target)
            ev_file = ev_dir / f"{target}.evidence.json"
            ev_file.write_text(
                json.dumps(
                    {
                        "target": target,
                        "candidate_sha256": cand_sha,
                        "status": "passed",
                        "exit_code": 0,
                        "unit_tests_passed": True,
                        "unit_tests_executed": 12,
                        "tool_smoke_passed": True,
                        "vm_native_parity_passed": True,
                        "tls_capability_probe_passed": True,
                    }
                ),
                encoding="utf-8",
            )
            rec["evidence_path"] = str(ev_file)
            return rec

        collected = release_pipeline.collect_target_artifacts(
            cand_sha, store_path, build_with_evidence, cold=True, require_evidence=True
        )
        self.assertEqual(set(collected), set(release_pipeline.RELEASE_TARGETS))

        # Missing evidence fails closed when require_evidence=True.
        with self.assertRaises(SystemExit):
            release_pipeline.collect_target_artifacts(
                cand_sha, store_path, self._ok_target, cold=True, require_evidence=True
            )

    def test_pqc_dual_signature_receipt_passes_and_tamper_fails_closed(self):
        priv_path = self.work / "ed25519.key.pem"
        pub_path = self.work / "ed25519.pub.pem"
        subprocess.run(
            ["openssl", "genpkey", "-algorithm", "ED25519", "-out", str(priv_path)],
            check=True,
            capture_output=True,
        )
        subprocess.run(
            ["openssl", "pkey", "-in", str(priv_path), "-pubout", "-out", str(pub_path)],
            check=True,
            capture_output=True,
        )
        priv_pem = priv_path.read_bytes()
        pub_pem = pub_path.read_bytes()
        pqc_pk = "ab" * 2592

        def fake_mldsa87_sign(payload: bytes) -> str:
            return hashlib.sha256(b"mldsa87:" + payload).hexdigest() * 144 + "00" * 19

        def fake_mldsa87_verify(payload: bytes, sig_hex: str, pk_hex: str) -> bool:
            return pk_hex == pqc_pk and sig_hex == fake_mldsa87_sign(payload)

        rec = make_valid_receipt("gate-security", signed=False)
        dual = release_receipts.sign_gate_receipt(
            rec,
            auth_mode="portable-pqc",
            private_key_pem=priv_pem,
            pubkey_pem=pub_pem,
            pqc_pk_hex=pqc_pk,
            pqc_sign_fn=fake_mldsa87_sign,
        )
        self.assertEqual(dual["auth"]["algorithm"], "ed25519+mldsa87")
        ok, reason = release_receipts.verify_gate_receipt_auth(
            dual,
            auth_mode="portable-pqc",
            pinned_pubkey_pem=pub_pem,
            pinned_pqc_pubkey_hex=pqc_pk,
            pqc_verify_fn=fake_mldsa87_verify,
        )
        self.assertTrue(ok, reason)

        # Tampering Ed25519 fails closed.
        tampered_ed = json.loads(json.dumps(dual))
        s = tampered_ed["auth"]["signature"]
        tampered_ed["auth"]["signature"] = ("1" if s[0] == "0" else "0") + s[1:]
        ok_ed, _ = release_receipts.verify_gate_receipt_auth(
            tampered_ed,
            auth_mode="portable-pqc",
            pinned_pubkey_pem=pub_pem,
            pinned_pqc_pubkey_hex=pqc_pk,
            pqc_verify_fn=fake_mldsa87_verify,
        )
        self.assertFalse(ok_ed)

        # Tampering ML-DSA-87 fails closed.
        tampered_pq = json.loads(json.dumps(dual))
        ps = tampered_pq["auth"]["pqc_signature"]
        tampered_pq["auth"]["pqc_signature"] = ("1" if ps[0] == "0" else "0") + ps[1:]
        ok_pq, _ = release_receipts.verify_gate_receipt_auth(
            tampered_pq,
            auth_mode="portable-pqc",
            pinned_pubkey_pem=pub_pem,
            pinned_pqc_pubkey_hex=pqc_pk,
            pqc_verify_fn=fake_mldsa87_verify,
        )
        self.assertFalse(ok_pq)


class ReleasePipelineDirectNoBypassTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.home = self.work / "home"
        self.home.mkdir()
        self.enterContext(patch.dict(os.environ, {"HOME": str(self.home)}))

    def test_direct_blocks_failing_gates_before_commit_tag_or_push(self):
        plan = {
            "gates_passed": False,
            "gate_violations": 2,
            "dirty_tasks": ["gate-standards"],
            "cached_tasks": [],
            "gate_plans": [],
            "requires_package_rebuild": False,
            "requires_site_rebuild": False,
            "requires_zenodo_publish": False,
            "ready_to_release": False,
        }
        with (
            patch.object(release_pipeline, "run"),
            patch.object(release_pipeline, "read_version", return_value="0.9.9"),
            patch.object(release_pipeline, "resolve_prpl_bin", return_value="/fake/prpl"),
            patch.object(release_pipeline, "query_release_plan", return_value=plan),
            patch.object(release_pipeline, "maybe_commit") as mock_commit,
            patch.object(release_pipeline, "ensure_tag") as mock_tag,
            patch.object(release_pipeline, "seal_local_qualification") as mock_seal,
            patch.object(release_pipeline, "push_release_refs") as mock_push,
        ):
            with self.assertRaises(SystemExit) as ctx:
                release_pipeline.main(["--direct", "--commit", "chore: direct test"])
        self.assertIn("Hypergraph gates failed", str(ctx.exception))
        mock_commit.assert_not_called()
        mock_tag.assert_not_called()
        mock_seal.assert_not_called()
        mock_push.assert_not_called()

    def test_direct_enforces_seal_and_blocks_tag_and_push_on_seal_failure(self):
        receipts_path = self.work / "direct-receipts.jsonl"
        rows = make_full_receipts(cold=True, candidate_sha=CANDIDATE_SHA)
        receipts_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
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
        with (
            patch.object(release_pipeline, "run"),
            patch.object(release_pipeline, "read_version", return_value="0.9.9"),
            patch.object(release_pipeline, "resolve_prpl_bin", return_value="/fake/prpl"),
            patch.object(release_pipeline, "resolve_task_bin", return_value="/fake/prpl-task"),
            patch.object(release_pipeline, "query_release_plan", return_value=plan),
            patch.object(release_pipeline, "enforce_strict_gates") as mock_strict,
            patch.object(release_pipeline, "_candidate_sha256", return_value=CANDIDATE_SHA),
            patch.object(release_pipeline, "enforce_hypergraph_policies", return_value={"passed": True, "decision": "allow"}),
            patch.object(release_pipeline, "maybe_commit"),
            patch.object(release_pipeline, "seal_local_qualification", side_effect=SystemExit("seal rejected")) as mock_seal,
            patch.object(release_pipeline, "ensure_tag") as mock_tag,
            patch.object(release_pipeline, "push_release_refs") as mock_push,
        ):
            with self.assertRaises(SystemExit) as ctx:
                release_pipeline.main(["--direct", "--receipts", str(receipts_path)])
        self.assertIn("seal rejected", str(ctx.exception))
        expected_cli = str(ROOT / "target/release/prpl") if os.environ.get("PRPL_NO_CACHE") == "1" else "/fake/prpl"
        mock_strict.assert_called_once_with(expected_cli)
        mock_seal.assert_called_once_with(str(receipts_path))
        mock_tag.assert_not_called()
        mock_push.assert_not_called()

    def test_push_release_refs_never_passes_no_verify(self):
        for direct in (False, True):
            with patch.object(release_pipeline, "run") as mock_run:
                release_pipeline.push_release_refs("v0.9.9", direct=direct)
            mock_run.assert_called_once_with(["git", "push", "--atomic", "origin", "main", "v0.9.9"])
            self.assertNotIn("--no-verify", mock_run.call_args[0][0])


if __name__ == "__main__":
    unittest.main()
