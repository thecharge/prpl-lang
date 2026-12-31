"""Hardening and assurance tests for prpl-task and scripts/release_pipeline.py (Wave 1B)."""

from __future__ import annotations

import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import release_pipeline


def resolve_bins() -> tuple[Path, Path]:
    task_bin = ROOT / "target/bin/prpl-task"
    for cand in (ROOT / "target/debug/prpl", ROOT / "target/release/prpl"):
        if cand.is_file():
            return task_bin, cand
    raise RuntimeError("No prpl binary found under target/debug/prpl or target/release/prpl")


def validate_trace_spans(report_path: Path) -> list[dict]:
    rows = [json.loads(line) for line in report_path.read_bytes().splitlines() if line.strip()]
    assert rows, "expected non-empty JSONL report"
    ids = {row["span_id"] for row in rows}
    assert len(ids) == len(rows), "duplicate span_id in report"
    assert len({row["trace_id"] for row in rows}) == 1, "multiple trace_ids in report"
    roots = [row for row in rows if row["parent_span_id"] == "0" * 16]
    assert len(roots) == 1, f"expected single root span, found {len(roots)}"
    valid_parents = ids | {"0" * 16}
    for row in rows:
        assert row["parent_span_id"] in valid_parents, f"orphan parent {row['parent_span_id']}"
        assert row["end_time_unix_nano"] - row["start_time_unix_nano"] == row["duration_ns"]
    return rows


class TaskHardeningTests(unittest.TestCase):
    runner: Path
    cli: Path

    @classmethod
    def setUpClass(cls):
        if not hasattr(cls, "cli") or not hasattr(cls, "runner"):
            cls.runner, cls.cli = resolve_bins()

    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.env = dict(os.environ, PRPL_BIN=str(self.cli))
        self.env.pop("PRPL_NO_CACHE", None)

    def run_task(
        self,
        *args: str,
        env_extra: dict[str, str] | None = None,
        timeout: int = 20,
    ) -> subprocess.CompletedProcess[str]:
        env = dict(self.env)
        if env_extra:
            env.update(env_extra)
        return subprocess.run(
            [str(self.runner), *args],
            cwd=self.work,
            env=env,
            text=True,
            capture_output=True,
            timeout=timeout,
        )

    def test_1_6_hypergraph_verifier_mutation_negative_control(self):
        (self.work / "input.txt").write_text("unchanged-input\n", encoding="utf-8")
        check = self.work / "check.sh"
        check.write_text("#!/bin/sh\necho ok >> runs.log\nexit 0\n", encoding="utf-8")
        check.chmod(0o755)
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "method: hypergraph\n"
            "tasks:\n"
            "  gate:\n"
            "    sources: [input.txt, check.sh]\n"
            "    cmds: ['sh check.sh']\n",
            encoding="utf-8",
        )
        r1 = self.run_task("gate")
        self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
        r2 = self.run_task("gate")
        self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)
        self.assertIn("[UP-TO-DATE] gate", r2.stdout)
        self.assertEqual(len((self.work / "runs.log").read_text().splitlines()), 1)

        # Mutate verifier script to exit 13 without touching input.txt
        check.write_text("#!/bin/sh\necho mutated >> runs.log\nexit 13\n", encoding="utf-8")
        r3 = self.run_task("gate")
        self.assertNotEqual(r3.returncode, 0, "mutated verifier must re-execute and fail")
        self.assertNotIn("[UP-TO-DATE] gate", r3.stdout)
        self.assertEqual((self.work / "runs.log").read_text().splitlines(), ["ok", "mutated"])

    def test_1_7_and_13_2_receipt_inventory_reason_and_tamper_invalidation(self):
        (self.work / "src.txt").write_text("v1\n", encoding="utf-8")
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  build:\n"
            "    method: checksum\n"
            "    sources: [src.txt]\n"
            "    cmds: ['echo ran >> count.log']\n",
            encoding="utf-8",
        )
        rep1 = self.work / "r1.jsonl"
        r1 = self.run_task("--report", str(rep1), "build")
        self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
        rows1 = validate_trace_spans(rep1)
        task1 = [r for r in rows1 if r["name"] == "task.build"][0]["attributes"]
        self.assertIn(task1["cache_reason"], ("checksum_miss", "receipt_absent"))
        self.assertEqual(task1["evidence"], "tested")
        for field in ("closure_digest", "verifier_digest", "env_digest", "toolchain_digest"):
            self.assertTrue(task1[field], f"missing {field}")
        self.assertTrue(any("src.txt:" in item for item in task1["closure_inventory"]))

        rep2 = self.work / "r2.jsonl"
        r2 = self.run_task("--report", str(rep2), "build")
        self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)
        rows2 = validate_trace_spans(rep2)
        task2 = [r for r in rows2 if r["name"] == "task.build"][0]["attributes"]
        self.assertEqual(task2["cache_reason"], "checksum_hit")
        self.assertEqual(task2["outcome"], "UP-TO-DATE")

        # Tamper with stored receipt field -> must invalidate cache
        receipt_files = list((self.work / ".task/receipts").glob("*.json"))
        self.assertEqual(len(receipt_files), 1)
        tampered = json.loads(receipt_files[0].read_text(encoding="utf-8"))
        tampered["verifier_digest"] = "0" * 64
        receipt_files[0].write_text(json.dumps(tampered), encoding="utf-8")

        rep3 = self.work / "r3.jsonl"
        r3 = self.run_task("--report", str(rep3), "build")
        self.assertEqual(r3.returncode, 0, r3.stderr + r3.stdout)
        rows3 = validate_trace_spans(rep3)
        task3 = [r for r in rows3 if r["name"] == "task.build"][0]["attributes"]
        self.assertEqual(task3["cache_reason"], "receipt_tampered")
        self.assertEqual(len((self.work / "count.log").read_text().splitlines()), 2)

    def test_5_3_duplicate_task_name_rejected(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  lint:\n"
            "    cmds: ['echo first']\n"
            "  lint:\n"
            "    cmds: ['echo second']\n",
            encoding="utf-8",
        )
        res = self.run_task("lint")
        self.assertNotEqual(res.returncode, 0)
        combined = res.stdout + res.stderr
        self.assertIn("duplicate", combined.lower())
        self.assertIn("lint", combined)

    def test_5_4_dotenv_edit_invalidates_checksum_and_hypergraph(self):
        (self.work / "in.txt").write_text("fixed\n", encoding="utf-8")
        dotenv = self.work / ".env"
        dotenv.write_text("GREETING=alpha\n", encoding="utf-8")
        for method in ("checksum", "hypergraph"):
            log = self.work / f"{method}.log"
            (self.work / "Taskfile.yml").write_text(
                "version: '3'\n"
                "dotenv: ['.env']\n"
                "tasks:\n"
                f"  emit_{method}:\n"
                f"    method: {method}\n"
                "    sources: [in.txt]\n"
                f"    cmds: ['echo \"$GREETING\" >> {log.name}']\n",
                encoding="utf-8",
            )
            self.assertEqual(self.run_task(f"emit_{method}").returncode, 0)
            r_hit = self.run_task(f"emit_{method}")
            self.assertIn("UP-TO-DATE", r_hit.stdout)
            dotenv.write_text(f"GREETING=beta_{method}\n", encoding="utf-8")
            r_miss = self.run_task(f"emit_{method}")
            self.assertEqual(r_miss.returncode, 0, r_miss.stderr + r_miss.stdout)
            self.assertNotIn("UP-TO-DATE", r_miss.stdout)
            lines = log.read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(lines), 2, f"{method} should rebuild after .env edit")

    def test_5_5_missing_generates_forces_rebuild_even_when_status_zero(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  gen:\n"
            "    status: ['true']\n"
            "    generates: [artifact.out]\n"
            "    cmds: ['echo built > artifact.out && echo run >> gen.log']\n",
            encoding="utf-8",
        )
        r1 = self.run_task("gen")
        self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
        self.assertTrue((self.work / "artifact.out").is_file())
        r2 = self.run_task("gen")
        self.assertIn("[UP-TO-DATE] gen", r2.stdout)

        # Delete generated artifact while status: still exits 0 -> must rebuild
        (self.work / "artifact.out").unlink()
        r3 = self.run_task("gen")
        self.assertEqual(r3.returncode, 0, r3.stderr + r3.stdout)
        self.assertNotIn("[UP-TO-DATE] gen", r3.stdout)
        self.assertTrue((self.work / "artifact.out").is_file())
        self.assertEqual(len((self.work / "gen.log").read_text().splitlines()), 2)

    def test_5_6_diamond_deps_fan_in_and_dynamic_sh_vars(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  root:\n"
            "    deps: [left, right]\n"
            "    cmds: ['echo root >> order.log']\n"
            "  left:\n"
            "    deps: [leaf]\n"
            "    cmds: ['echo left >> order.log']\n"
            "  right:\n"
            "    deps: [leaf]\n"
            "    cmds: ['echo right >> order.log']\n"
            "  leaf:\n"
            "    cmds: ['echo leaf >> order.log']\n",
            encoding="utf-8",
        )
        res = self.run_task("root")
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        lines = (self.work / "order.log").read_text(encoding="utf-8").splitlines()
        self.assertEqual(lines.count("leaf"), 1, f"diamond leaf ran more than once: {lines}")

        # Dynamic sh: var interpolation + cache invalidation
        (self.work / "src.txt").write_text("fixed\n", encoding="utf-8")
        token = self.work / "token.txt"
        token.write_text("v1\n", encoding="utf-8")
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "vars:\n"
            "  DYN:\n"
            "    sh: cat token.txt\n"
            "tasks:\n"
            "  show:\n"
            "    method: checksum\n"
            "    sources: [src.txt]\n"
            "    cmds: ['echo \"{{.DYN}}\" >> dyn.log']\n",
            encoding="utf-8",
        )
        self.assertEqual(self.run_task("show").returncode, 0)
        self.assertIn("UP-TO-DATE", self.run_task("show").stdout)
        token.write_text("v2\n", encoding="utf-8")
        r_dyn = self.run_task("show")
        self.assertEqual(r_dyn.returncode, 0, r_dyn.stderr + r_dyn.stdout)
        self.assertNotIn("UP-TO-DATE", r_dyn.stdout)
        self.assertEqual((self.work / "dyn.log").read_text(encoding="utf-8").splitlines(), ["v1", "v2"])

    def test_5_7_concurrent_writers_and_interrupt_atomic_receipts(self):
        (self.work / "in.txt").write_text("stable\n", encoding="utf-8")
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  fast:\n"
            "    method: checksum\n"
            "    sources: [in.txt]\n"
            "    cmds: ['echo ok >/dev/null']\n"
            "  slow:\n"
            "    method: checksum\n"
            "    sources: [in.txt]\n"
            "    cmds: ['touch started && sleep 30']\n",
            encoding="utf-8",
        )
        procs = [
            subprocess.Popen(
                [str(self.runner), "-f", "fast"],
                cwd=self.work,
                env=self.env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            for _ in range(4)
        ]
        for proc in procs:
            _, err = proc.communicate(timeout=20)
            self.assertEqual(proc.returncode, 0, err)
        receipts = list((self.work / ".task/receipts").glob("*.json"))
        self.assertEqual(len(receipts), 1)
        data = json.loads(receipts[0].read_text(encoding="utf-8"))
        self.assertEqual(data["evidence"], "tested")

        # Interrupt slow task -> must NOT write a green receipt
        with subprocess.Popen(
            [str(self.runner), "slow"],
            cwd=self.work,
            env=self.env,
            start_new_session=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        ) as slow_proc:
            deadline = time.monotonic() + 5
            while not (self.work / "started").exists() and slow_proc.poll() is None and time.monotonic() < deadline:
                time.sleep(0.02)
            os.killpg(slow_proc.pid, signal.SIGINT)
            slow_proc.wait(timeout=5)
            self.assertNotEqual(slow_proc.returncode, 0)
        # Only fast's receipt exists; slow never recorded a green receipt
        receipt_tasks = {json.loads(p.read_text(encoding="utf-8"))["task"] for p in (self.work / ".task/receipts").glob("*.json")}
        self.assertNotIn("slow", receipt_tasks)

    def test_5_8_report_span_parent_consistency_and_failed_cancelled_statuses(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  ok:\n"
            "    cmds: ['true']\n"
            "  boom:\n"
            "    cmds: ['exit 7']\n"
            "  sla_breach:\n"
            "    cmds: ['sleep 2']\n",
            encoding="utf-8",
        )
        rep_ok = self.work / "ok.jsonl"
        self.assertEqual(self.run_task("--report", str(rep_ok), "ok").returncode, 0)
        rows_ok = validate_trace_spans(rep_ok)
        self.assertTrue(all(r["status"] == "OK" for r in rows_ok))

        rep_fail = self.work / "fail.jsonl"
        self.assertNotEqual(self.run_task("--report", str(rep_fail), "boom").returncode, 0)
        rows_fail = validate_trace_spans(rep_fail)
        root_fail = [r for r in rows_fail if r["parent_span_id"] == "0" * 16][0]
        task_fail = [r for r in rows_fail if r["name"] == "task.boom"][0]
        self.assertEqual(root_fail["status"], "ERROR")
        self.assertEqual(task_fail["attributes"]["task_status"], "failed")

        rep_sla = self.work / "sla.jsonl"
        self.assertNotEqual(self.run_task("--report", str(rep_sla), "--sla", "1", "sla_breach").returncode, 0)
        rows_sla = validate_trace_spans(rep_sla)
        root_sla = [r for r in rows_sla if r["parent_span_id"] == "0" * 16][0]
        self.assertEqual(root_sla["status"], "ERROR")
        self.assertEqual(root_sla["attributes"]["task_status"], "cancelled")

    def test_1_8_and_7_7_and_13_3_release_pipeline_cold_and_evidence_authorization(self):
        # Verify Taskfile.yml wires all 4 release modes
        taskfile_text = (ROOT / "Taskfile.yml").read_text(encoding="utf-8")
        for mode in ("release-plan:", "release-publish:", "release-cold:", "release-direct:"):
            self.assertIn(mode, taskfile_text)

        # Evidence-bound receipt authorization unit checks (7.7)
        base_receipt = {
            "task": "gate-formal",
            "closure_digest": "a" * 64,
            "verifier_digest": "b" * 64,
            "env_digest": "c" * 64,
            "toolchain_digest": "d" * 64,
            "cache_reason": "hypergraph_miss",
        }
        for bad_level in ("bounded", "tested", "unknown", "failed"):
            rec = dict(base_receipt, evidence=bad_level)
            with self.assertRaises(SystemExit):
                release_pipeline.authorize_release_receipts([rec])

        import hashlib
        import release_receipts

        auth_key = b"t" * 32
        good_rec = release_receipts.sign_gate_receipt(
            dict(
                base_receipt,
                evidence="proved",
                output_sha256="e" * 64,
                exit_code=0,
                status="passed",
            ),
            auth_mode="local",
            key=auth_key,
        )
        full_receipts = [
            release_receipts.sign_gate_receipt(
                dict(
                    base_receipt,
                    task=gate,
                    verifier_digest=hashlib.sha256(f"verifier:{gate}".encode("utf-8")).hexdigest(),
                    output_sha256=hashlib.sha256(f"output:{gate}".encode("utf-8")).hexdigest(),
                    exit_code=0,
                    status="passed",
                    evidence="proved" if gate in release_pipeline.REQUIRED_PROVED_GATES else "tested",
                ),
                auth_mode="local",
                key=auth_key,
            )
            for gate in sorted(release_pipeline.MANDATORY_GATES)
        ]
        release_pipeline.authorize_release_receipts(full_receipts, cold=True, auth_mode="local", auth_key=auth_key)

        # Single-gate receipt without the remaining mandatory gates must fail
        with self.assertRaises(SystemExit):
            release_pipeline.authorize_release_receipts([good_rec], cold=True, auth_mode="local", auth_key=auth_key)

        # Cold mode must refuse cache reuse
        cached_receipts = [
            dict(r, cache_reason="hypergraph_hit") if r["task"] == "gate-formal" else r
            for r in full_receipts
        ]
        with self.assertRaises(SystemExit):
            release_pipeline.authorize_release_receipts(cached_receipts, cold=True, auth_mode="local", auth_key=auth_key)

        # CLI --dry-run and --cold --dry-run (1.8 & 13.3)
        dry = subprocess.run(
            ["python3", "-B", "scripts/release_pipeline.py", "--dry-run"],
            cwd=ROOT,
            text=True,
            capture_output=True,
            timeout=180,
        )
        self.assertIn("{", dry.stdout, dry.stderr + dry.stdout)
        dry_json = json.loads(dry.stdout[dry.stdout.index("{") :])
        self.assertEqual(dry.returncode, 0 if dry_json["gates_passed"] else 1, dry.stderr + dry.stdout)
        self.assertIn("gate_plans", dry_json)

        cold = subprocess.run(
            ["python3", "-B", "scripts/release_pipeline.py", "--cold", "--dry-run"],
            cwd=ROOT,
            text=True,
            capture_output=True,
            timeout=180,
        )
        self.assertIn("{", cold.stdout, cold.stderr + cold.stdout)
        cold_json = json.loads(cold.stdout[cold.stdout.index("{") :])
        self.assertEqual(cold.returncode, 0 if cold_json["gates_passed"] else 1, cold.stderr + cold.stdout)
        self.assertTrue(cold_json["cold"])
        self.assertEqual(cold_json["cached_tasks"], [])
        self.assertTrue(all(g["status"] == "forced_cold" for g in cold_json["gate_plans"]))

        # Negative control via CLI --receipts with Bounded receipt for gate-formal
        bad_file = self.work / "bad_receipts.json"
        bad_file.write_text(json.dumps([dict(base_receipt, evidence="bounded")]), encoding="utf-8")
        neg = subprocess.run(
            ["python3", "-B", "scripts/release_pipeline.py", "--cold", "--dry-run", "--receipts", str(bad_file)],
            cwd=ROOT,
            text=True,
            capture_output=True,
            timeout=180,
        )
        self.assertNotEqual(neg.returncode, 0)
        self.assertIn("does not satisfy required 'proved'", neg.stderr + neg.stdout)

    def test_v3_includes_namespace_flatten_optional_internal_vars_and_cycle(self):
        sub_dir = self.work / "sub"
        sub_dir.mkdir()
        (sub_dir / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  hello:\n"
            "    desc: Sub hello\n"
            "    cmds: ['echo \"{{.WHO}}\" > sub_out.txt']\n",
            encoding="utf-8",
        )
        (self.work / "flat.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  root_flat:\n"
            "    desc: Flattened task\n"
            "    cmds: ['echo flat_ok > flat.txt']\n",
            encoding="utf-8",
        )
        (self.work / "hidden.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  secret:\n"
            "    desc: Hidden task\n"
            "    cmds: ['echo secret']\n",
            encoding="utf-8",
        )
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "includes:\n"
            "  sub:\n"
            "    taskfile: ./sub/Taskfile.yml\n"
            "    dir: ./sub\n"
            "    vars:\n"
            "      WHO: from_include\n"
            "  flat:\n"
            "    taskfile: ./flat.yml\n"
            "    flatten: true\n"
            "  priv:\n"
            "    taskfile: ./hidden.yml\n"
            "    internal: true\n"
            "  opt:\n"
            "    taskfile: ./does_not_exist.yml\n"
            "    optional: true\n"
            "tasks:\n"
            "  main:\n"
            "    deps: [sub:hello, root_flat]\n",
            encoding="utf-8",
        )
        lst = self.run_task("--list-all")
        self.assertEqual(lst.returncode, 0, lst.stderr + lst.stdout)
        self.assertIn("sub:hello", lst.stdout)
        self.assertIn("root_flat", lst.stdout)
        self.assertNotIn("priv:secret", lst.stdout)
        res = self.run_task("main")
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        self.assertEqual((sub_dir / "sub_out.txt").read_text(encoding="utf-8").strip(), "from_include")
        self.assertEqual((self.work / "flat.txt").read_text(encoding="utf-8").strip(), "flat_ok")

        # Include cycle must be rejected
        (self.work / "a.yml").write_text("version: '3'\nincludes:\n  b: ./b.yml\ntasks:\n  t:\n    cmds: ['true']\n", encoding="utf-8")
        (self.work / "b.yml").write_text("version: '3'\nincludes:\n  a: ./a.yml\ntasks:\n  t:\n    cmds: ['true']\n", encoding="utf-8")
        cyc = self.run_task("-t", "a.yml", "t")
        self.assertNotEqual(cyc.returncode, 0)
        self.assertIn("include cycle", (cyc.stdout + cyc.stderr).lower())

    def test_v3_preconditions_fail_before_cmds_with_custom_msg(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  guarded:\n"
            "    preconditions:\n"
            "      - sh: test -f required.flag\n"
            "        msg: 'required.flag is missing!'\n"
            "    cmds: ['touch ran.marker']\n",
            encoding="utf-8",
        )
        r1 = self.run_task("guarded")
        self.assertNotEqual(r1.returncode, 0)
        self.assertIn("required.flag is missing!", r1.stdout + r1.stderr)
        self.assertFalse((self.work / "ran.marker").exists())
        (self.work / "required.flag").write_text("ok\n", encoding="utf-8")
        r2 = self.run_task("guarded")
        self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)
        self.assertTrue((self.work / "ran.marker").exists())

    def test_v3_for_loops_on_cmds_and_deps(self):
        (self.work / "f1.txt").write_text("1\n", encoding="utf-8")
        (self.work / "f2.txt").write_text("2\n", encoding="utf-8")
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "vars:\n"
            "  CSV: 'alpha,beta'\n"
            "tasks:\n"
            "  worker:\n"
            "    run: always\n"
            "    cmds: ['echo \"dep={{.ITEM}}\" >> loop.log']\n"
            "  all:\n"
            "    sources: [f1.txt, f2.txt]\n"
            "    deps:\n"
            "      - task: worker\n"
            "        for: [d1, d2]\n"
            "    cmds:\n"
            "      - for: [a, b]\n"
            "        cmd: 'echo \"list={{.ITEM}}\" >> loop.log'\n"
            "      - for: { var: CSV, split: ',', as: TOK }\n"
            "        cmd: 'echo \"var={{.TOK}}\" >> loop.log'\n"
            "      - for: sources\n"
            "        cmd: 'echo \"src={{.ITEM}}\" >> loop.log'\n",
            encoding="utf-8",
        )
        res = self.run_task("all")
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        lines = (self.work / "loop.log").read_text(encoding="utf-8").splitlines()
        self.assertEqual(lines, ["dep=d1", "dep=d2", "list=a", "list=b", "var=alpha", "var=beta", "src=f1.txt", "src=f2.txt"])

    def test_v3_defer_lifo_cmd_and_task_even_on_failure(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  cleanup:\n"
            "    cmds: ['echo cleanup_task >> defer.log']\n"
            "  job:\n"
            "    cmds:\n"
            "      - defer: 'echo first_defer >> defer.log'\n"
            "      - defer: { task: cleanup }\n"
            "      - 'echo body_step >> defer.log'\n"
            "      - 'exit 5'\n",
            encoding="utf-8",
        )
        res = self.run_task("job")
        self.assertNotEqual(res.returncode, 0)
        lines = (self.work / "defer.log").read_text(encoding="utf-8").splitlines()
        self.assertEqual(lines, ["body_step", "cleanup_task", "first_defer"])

    def test_v3_run_policies_always_once_when_changed(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  r_always:\n"
            "    run: always\n"
            "    cmds: ['echo \"{{.X}}\" >> always.log']\n"
            "  r_once:\n"
            "    run: once\n"
            "    cmds: ['echo \"{{.X}}\" >> once.log']\n"
            "  r_changed:\n"
            "    run: when_changed\n"
            "    cmds: ['echo \"{{.X}}\" >> changed.log']\n"
            "  driver:\n"
            "    cmds:\n"
            "      - task: r_always\n"
            "        vars: { X: '1' }\n"
            "      - task: r_always\n"
            "        vars: { X: '1' }\n"
            "      - task: r_once\n"
            "        vars: { X: '1' }\n"
            "      - task: r_once\n"
            "        vars: { X: '2' }\n"
            "      - task: r_changed\n"
            "        vars: { X: 'a' }\n"
            "      - task: r_changed\n"
            "        vars: { X: 'a' }\n"
            "      - task: r_changed\n"
            "        vars: { X: 'b' }\n",
            encoding="utf-8",
        )
        res = self.run_task("driver")
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        self.assertEqual((self.work / "always.log").read_text().splitlines(), ["1", "1"])
        self.assertEqual((self.work / "once.log").read_text().splitlines(), ["1"])
        self.assertEqual((self.work / "changed.log").read_text().splitlines(), ["a", "b"])

    def test_v3_platforms_filter_skips_mismatch_and_runs_match(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  win_only:\n"
            "    platforms: [windows/arm64]\n"
            "    cmds: ['touch win.ran']\n"
            "  lin_only:\n"
            "    platforms: [linux/amd64]\n"
            "    cmds:\n"
            "      - cmd: 'echo mac >> plat.log'\n"
            "        platforms: [darwin]\n"
            "      - cmd: 'echo lin >> plat.log'\n"
            "        platforms: [linux]\n",
            encoding="utf-8",
        )
        r1 = self.run_task("win_only", env_extra={"PRPL_TASK_PLATFORM": "linux/amd64"})
        self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
        self.assertIn("[SKIPPED] win_only", r1.stdout)
        self.assertFalse((self.work / "win.ran").exists())
        r2 = self.run_task("lin_only", env_extra={"PRPL_TASK_PLATFORM": "linux/amd64"})
        self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)
        self.assertEqual((self.work / "plat.log").read_text().splitlines(), ["lin"])

    def test_v3_prompt_fails_closed_without_yes_and_passes_with_yes(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  danger:\n"
            "    prompt: 'Proceed with deploy?'\n"
            "    cmds: ['touch deployed.flag']\n",
            encoding="utf-8",
        )
        r_no = subprocess.run(
            [str(self.runner), "danger"],
            cwd=self.work,
            env=self.env,
            stdin=subprocess.DEVNULL,
            text=True,
            capture_output=True,
            timeout=15,
        )
        self.assertNotEqual(r_no.returncode, 0)
        self.assertIn("prompt declined", (r_no.stdout + r_no.stderr).lower())
        self.assertFalse((self.work / "deployed.flag").exists())

        r_yes = self.run_task("--yes", "danger")
        self.assertEqual(r_yes.returncode, 0, r_yes.stderr + r_yes.stdout)
        self.assertTrue((self.work / "deployed.flag").exists())

    def test_v3_ignore_error_per_cmd_and_per_task(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  cmd_ign:\n"
            "    cmds:\n"
            "      - cmd: 'exit 4'\n"
            "        ignore_error: true\n"
            "      - 'echo survived > cmd_ign.txt'\n"
            "  task_ign:\n"
            "    ignore_error: true\n"
            "    cmds: ['exit 3']\n",
            encoding="utf-8",
        )
        r1 = self.run_task("cmd_ign")
        self.assertEqual(r1.returncode, 0, r1.stderr + r1.stdout)
        self.assertEqual((self.work / "cmd_ign.txt").read_text().strip(), "survived")
        r2 = self.run_task("task_ign")
        self.assertEqual(r2.returncode, 0, r2.stderr + r2.stdout)

    def test_v3_fail_fast_parallel_deps_kills_siblings_and_preserves_passed_receipts(self):
        (self.work / "src.txt").write_text("ok\n", encoding="utf-8")
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  fast_pass:\n"
            "    method: checksum\n"
            "    sources: [src.txt]\n"
            "    cmds: ['echo fast_ok']\n"
            "  fast_fail:\n"
            "    cmds: ['sleep 0.3 && exit 1']\n"
            "  slow_sibling:\n"
            "    cmds: ['sleep 20 && touch slow_done']\n"
            "  wave:\n"
            "    deps: [fast_pass, fast_fail, slow_sibling]\n"
            "    cmds: ['echo never']\n",
            encoding="utf-8",
        )
        t0 = time.monotonic()
        res = self.run_task("-C", "4", "wave")
        elapsed = time.monotonic() - t0
        self.assertNotEqual(res.returncode, 0)
        self.assertLess(elapsed, 8.0, f"fail-fast wave took too long: {elapsed:.2f}s")
        self.assertFalse((self.work / "slow_done").exists())
        receipt_tasks = {
            json.loads(p.read_text(encoding="utf-8"))["task"]
            for p in (self.work / ".task/receipts").glob("*.json")
        }
        self.assertIn("fast_pass", receipt_tasks)

    def test_v3_live_html_otel_dashboard_and_cli_flags(self):
        (self.work / "in.txt").write_text("v1\n", encoding="utf-8")
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  build:\n"
            "    desc: Build artifact\n"
            "    summary: Builds the artifact from in.txt\n"
            "    method: checksum\n"
            "    sources: [in.txt]\n"
            "    cmds: ['echo built_ok']\n"
            "  win_skip:\n"
            "    platforms: [windows/arm64]\n"
            "    cmds: ['echo never']\n",
            encoding="utf-8",
        )
        summ = self.run_task("--summary", "build")
        self.assertEqual(summ.returncode, 0, summ.stderr + summ.stdout)
        self.assertIn("Builds the artifact from in.txt", summ.stdout)

        st_before = self.run_task("--status", "build")
        self.assertNotEqual(st_before.returncode, 0)

        ui_path = self.work / "out/dash.html"
        rep_path = self.work / "out/trace.jsonl"
        run1 = self.run_task(
            "--ui",
            str(ui_path),
            "--report",
            str(rep_path),
            "--output",
            "prefixed",
            "build",
            "win_skip",
            env_extra={"PRPL_TASK_PLATFORM": "linux/amd64"},
        )
        self.assertEqual(run1.returncode, 0, run1.stderr + run1.stdout)
        self.assertIn("[build] built_ok", run1.stdout)
        self.assertTrue(ui_path.is_file())
        self.assertTrue((self.work / ".task/dashboard.html").is_file())
        html = ui_path.read_text(encoding="utf-8")
        self.assertIn('data-refresh-sec="0"', html)
        self.assertIn("dataset.refreshSec", html)
        self.assertIn("OTel Span Timeline", html)
        self.assertIn("PASS", html)
        self.assertIn("SKIPPED", html)
        self.assertIn("built_ok", html)
        validate_trace_spans(rep_path)

        st_after = self.run_task("--status", "build")
        self.assertEqual(st_after.returncode, 0, st_after.stderr + st_after.stdout)

    def test_v3_parallel_wave_spans_and_dtcg_tokens_in_dashboard(self):
        (self.work / "Taskfile.yml").write_text(
            "version: '3'\n"
            "tasks:\n"
            "  gate_a:\n"
            "    cmds: ['echo a_ok']\n"
            "  gate_b:\n"
            "    cmds: ['echo b_ok']\n"
            "  wave:\n"
            "    deps: [gate_a, gate_b]\n"
            "    cmds: ['echo wave_done']\n",
            encoding="utf-8",
        )
        ui_path = self.work / "out/wave.html"
        rep_path = self.work / "out/wave.jsonl"
        res = self.run_task("--ui", str(ui_path), "--report", str(rep_path), "wave")
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
        html = ui_path.read_text(encoding="utf-8")
        self.assertIn("--bg:#242424;", html)
        self.assertIn("--accent:#f8bb5c;", html)
        self.assertIn("gate_a", html)
        self.assertIn("gate_b", html)
        self.assertIn("wave", html)
        validate_trace_spans(rep_path)

    def test_1_9_synthetic_identical_sha_and_unsigned_receipts_fail_closed(self):
        import hashlib
        import release_receipts

        cand = "a" * 64
        synthetic = [
            {
                "task": gate,
                "evidence": "proved" if gate in release_pipeline.REQUIRED_PROVED_GATES else "tested",
                "closure_digest": "b" * 64,
                "verifier_digest": "c" * 64,
                "env_digest": "d" * 64,
                "toolchain_digest": "e" * 64,
                "output_sha256": "f" * 64,
                "compiler_sha256": cand,
            }
            for gate in sorted(release_pipeline.MANDATORY_GATES)
        ]
        errs = release_pipeline.verify_evidence_receipts(synthetic, candidate_sha256=cand)
        self.assertTrue(any("duplicate verifier_digest" in e for e in errs), errs)
        self.assertTrue(any("exit_code" in e for e in errs), errs)
        self.assertTrue(any("status" in e for e in errs), errs)
        self.assertTrue(any("cryptographic receipt authentication failed" in e for e in errs), errs)

        key = b"k" * 32
        valid = [
            release_receipts.sign_gate_receipt(
                {
                    "task": gate,
                    "evidence": "proved" if gate in release_pipeline.REQUIRED_PROVED_GATES else "tested",
                    "closure_digest": "b" * 64,
                    "verifier_digest": hashlib.sha256(f"v:{gate}".encode("utf-8")).hexdigest(),
                    "env_digest": "d" * 64,
                    "toolchain_digest": "e" * 64,
                    "output_sha256": hashlib.sha256(f"o:{gate}".encode("utf-8")).hexdigest(),
                    "compiler_sha256": cand,
                    "exit_code": 0,
                    "status": "passed",
                },
                auth_mode="local",
                key=key,
            )
            for gate in sorted(release_pipeline.MANDATORY_GATES)
        ]
        self.assertEqual(
            release_pipeline.verify_evidence_receipts(
                valid, candidate_sha256=cand, auth_mode="local", auth_key=key
            ),
            [],
        )

    def test_standards_ui_guardrail_rejects_raw_html_and_hex(self):
        probe = (
            "import sys; sys.path.insert(0, 'tooling/standards'); import check; "
            "bad = check.scan_prpl_raw_ui('examples/app/view.prpl', 'let x = `<style>body{background:#0f172a}</style>`\\n'); "
            "assert len(bad) == 2, bad; "
            "clean = check.scan_prpl_raw_ui('examples/prpl_task/report.prpl', open('examples/prpl_task/report.prpl').read()); "
            "assert clean == [], clean"
        )
        res = subprocess.run(
            ["tooling/standards/run.sh", "-c", probe],
            cwd=ROOT,
            text=True,
            capture_output=True,
            timeout=30,
        )
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)


if __name__ == "__main__":
    TaskHardeningTests.runner, TaskHardeningTests.cli = resolve_bins()
    unittest.main()
