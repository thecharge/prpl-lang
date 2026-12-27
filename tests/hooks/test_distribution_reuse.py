"""A signed local rehearsal must describe a complete, unchanged candidate."""

import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import distribution_reuse as reuse
import release_receipts as receipts
from release_graph_fixture import rehearsal


class RehearsalEvidence(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.enterContext(patch.object(receipts, "TRUST", self.root / "private"))
        self.enterContext(patch.object(reuse, "ROOT", self.root))
        self.enterContext(patch.object(reuse, "CACHE", self.root / "cache"))
        self.verify = self.enterContext(patch.object(reuse, "verify"))
        self.folder = self.root / "target/delivery/evidence"
        self.folder.mkdir(parents=True)
        self.inputs = dict(commit="abc", version="1", source="tree", tools="tools",
                           environment="settings", mutations="verified")
        self.dist = reuse.retained(self.inputs)
        self.dist.mkdir(parents=True)
        (self.dist / "binary").write_bytes(b"release")
        (self.folder / "inputs.json").write_text(json.dumps(self.inputs))
        rehearsal(self.folder, "abc", "run")
        self.coverage = self.enterContext(patch.object(reuse, "verify_export"))
        path = self.folder / "coverage.json"
        path.write_text('{"fixture":true}')
        checks = self.folder / "checks.jsonl"
        rows = [json.loads(row) for row in checks.read_bytes().splitlines()]
        row, = [row for row in rows if row["stage"] == "check.delivery.coverage"]
        row["outputs"] = {"target/delivery/coverage-current.json": receipts.digest(path)}
        runtime = self.folder / "runtime-mutations.json"
        bundle = dict(cli="compiler", passed=True, builds=1)
        runtime.write_text(json.dumps(dict(**bundle, arm64=bundle, unavailable=[])))
        run, = [r for r in rows if r["stage"] == "check.delivery.runtime-mutations"]
        run["outputs"] = {"target/delivery/runtime-mutations.json": receipts.digest(runtime)}
        checks.write_text("".join(json.dumps(row) + "\n" for row in rows))
        oracle = [dict(id=f"T{i:02d}", passed=True, detail="ok") for i in range(1, 51)]
        (self.folder / "oracle.json").write_text(json.dumps(oracle))
        self.benchmarks = self.enterContext(patch.object(reuse.release_benchmarks, "verify"))
        for name in reuse.release_benchmarks.REPORTS:
            path = self.folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("test bytes")
        self.cleanup = dict(exit=0, errors=[], elapsed_seconds=30, limit_seconds=3600, owner="run")
        (self.folder / "cleanup.json").write_text(json.dumps(self.cleanup))
        reuse.record(self.folder, self.inputs, "compiler")
        self.verify.assert_called_once_with(self.dist, "1", "abc", "compiler")
        self.verify.reset_mock()

    def test_coverage_must_match_the_observed_check_before_sealing(self):
        path = self.folder / "coverage.json"
        path.write_text("changed")
        with self.assertRaisesRegex(ValueError, "coverage output"):
            reuse.finish(self.folder)
        path.write_text('{"fixture":true}')
        reuse.finish(self.folder)
        self.coverage.assert_called_once_with({"fixture": True})

    def test_runtime_mutation_output_is_bound_to_the_compiler(self):
        path = self.folder / "runtime-mutations.json"
        previous = path.read_bytes()
        path.write_text("changed")
        with self.assertRaisesRegex(ValueError, "runtime mutation output"):
            reuse.finish(self.folder)
        path.write_bytes(previous)
        record = self.folder / "candidate.json"
        candidate = json.loads(record.read_text())
        record.write_text(json.dumps(dict(candidate, compiler="foreign")))
        with self.assertRaisesRegex(ValueError, "runtime mutation result"):
            reuse.finish(self.folder)
        record.write_text(json.dumps(candidate))
        reuse.finish(self.folder)
        reuse.validated(self.inputs)

    def test_invalid_candidate_benchmarks_cannot_seal(self):
        self.benchmarks.side_effect = ValueError("wrong binary")
        with self.assertRaisesRegex(ValueError, "wrong binary"):
            reuse.finish(self.folder)
        self.benchmarks.assert_called_once_with(self.folder, "abc", "compiler", "run")
        self.benchmarks.side_effect = None
        reuse.finish(self.folder)
        reuse.validated(self.inputs)

    def test_incomplete_or_failed_reference_programs_cannot_seal(self):
        path = self.folder / "oracle.json"
        rows = json.loads(path.read_bytes())
        for change in (dict(id="T02"), dict(passed=False), dict(passed=1), dict(detail="skipped"), dict(id="T51")):
            path.write_text(json.dumps([dict(rows[0], **change), *rows[1:]]))
            with self.assertRaisesRegex(ValueError, "reference program"):
                reuse.finish(self.folder)
        path.write_text(json.dumps(rows[:-1]))
        with self.assertRaisesRegex(ValueError, "Missing reference"):
            reuse.finish(self.folder)
        path.write_text(json.dumps(rows[::-1]))
        reuse.finish(self.folder)
        reuse.validated(self.inputs)

    def test_missing_failed_or_extra_checks_cannot_seal(self):
        path = self.folder / "checks.jsonl"
        rows = path.read_text().splitlines(keepends=True)
        for data in (rows[1:], rows + rows[:1], [rows[0].replace('"exit": 0', '"exit": 1'), *rows[1:]]):
            path.write_text("".join(data))
            with self.assertRaisesRegex(ValueError, "release checks"):
                reuse.finish(self.folder)
        path.write_text("".join(rows))
        reuse.finish(self.folder)
        reuse.validated(self.inputs)

    def test_filtered_rehearsals_cannot_seal(self):
        path = self.folder / "selection.json"
        original = path.read_bytes()
        for mode, excluded in [("none", []), ("all", ["fuzz"])]:
            path.write_text(json.dumps({"exclude_tests": excluded, "bench_mode": mode}))
            with self.assertRaisesRegex(ValueError, "filtered rehearsal"):
                reuse.finish(self.folder)
        path.write_bytes(original)
        reuse.finish(self.folder)
        reuse.validated(self.inputs)

    def test_asset_replacement_during_verification_is_rejected(self):
        self.verify.side_effect = lambda *_: (self.dist / "binary").write_bytes(b"replacement")
        with self.assertRaisesRegex(ValueError, "changed during verification"):
            reuse.record(self.folder, self.inputs, "compiler")

    def test_exact_reuse_checks_provenance_and_copies_independent_bytes(self):
        reuse.finish(self.folder)
        output = self.root / "reviewed"
        compiler = self.root / "compiler"
        reuse.reuse(self.inputs, output, compiler)
        self.verify.assert_called_once_with(self.dist, "1", "abc", "compiler")
        self.assertEqual(compiler.read_text(), "compiler\n")
        (output / "binary").write_bytes(b"changed")
        self.assertEqual((self.dist / "binary").read_bytes(), b"release")

    def test_input_changes_require_fresh_checks(self):
        reuse.finish(self.folder)
        for key in self.inputs:
            changed = {**self.inputs, key: "changed"}
            with self.subTest(key=key), self.assertRaises((ValueError, FileNotFoundError)):
                reuse.validated(changed)
            with self.assertRaises(ValueError):
                reuse.record(self.folder, changed, "compiler")
        reuse.validated(self.inputs)

    def test_failed_cleanup_timeout_and_incomplete_distribution_cannot_seal(self):
        cleanup = self.folder / "cleanup.json"
        for change in (dict(exit=1), dict(errors=["failure"]), dict(elapsed_seconds=3601)):
            cleanup.write_text(json.dumps({**self.cleanup, **change}))
            with self.assertRaises(ValueError):
                reuse.finish(self.folder)
        cleanup.write_text(json.dumps(self.cleanup))
        report = self.folder / "distribution.json"
        incomplete = json.loads(report.read_bytes())
        incomplete["stages"].pop()
        report.write_text(json.dumps(incomplete))
        with self.assertRaises(ValueError):
            reuse.finish(self.folder)
        self.assertFalse(reuse.CACHE.exists())

    def test_tampering_and_recovery(self):
        reuse.finish(self.folder)
        signed = reuse.CACHE / reuse.PURPOSE / "abc.json"
        for target in [signed, self.dist / "binary", *(self.folder / name for name in reuse.REPORTS)]:
            original = target.read_bytes()
            target.write_bytes(b"{}" if target != signed else original.replace(b"compiler", b"modified"))
            with self.assertRaises(ValueError):
                reuse.validated(self.inputs)
            target.write_bytes(original)
            reuse.validated(self.inputs)
        (self.dist / "extra").write_bytes(b"more")
        with self.assertRaises(ValueError):
            reuse.validated(self.inputs)


if __name__ == "__main__":
    unittest.main()
