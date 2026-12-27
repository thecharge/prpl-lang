"""Authenticated Cargo replay checkpoints must survive interruptions, never stale inputs."""

from contextlib import closing
from copy import deepcopy
import json
from pathlib import Path
import unittest
from unittest.mock import patch

from test_mutation_bundle_replay import ReplayFixture
import hypergraph_db as graph
import mutation_bundle_controls as baseline
import mutation_bundle_replay as replay
import release_receipts as receipts


class CargoCacheTests(ReplayFixture):
    def setUp(self):
        super().setUp()
        self.enterContext(patch.object(graph, "ROOT", self.work / "source"))
        self.enterContext(patch.object(graph, "DEFAULT_DB", self.work / "test.sqlite"))
        self.enterContext(patch.object(receipts, "TRUST", self.work / "trust"))
        self.conn = self.enterContext(closing(graph.connect(graph.DEFAULT_DB)))
        graph.add_hyperedge(self.conn, ["idx:dep", "crate:probe", "crate:dependency"])
        self.conn.commit()
        self.dependency = self.work / "source/crates/dependency/src/lib.rs"
        self.dependency.parent.mkdir(parents=True)
        self.dependency.write_text("original")
        entries = json.loads((self.work / "binaries.json").read_bytes())["binaries"]
        self.pristine = baseline.manifest(baseline.targets_from_records(entries))
        self.controls = [dict(t, passed=len(t["tests"])) for t in self.pristine]

    def cached(self, **changes):
        options = dict(cache_key="candidate", pristine=self.pristine, controls=self.controls)
        return self.replay(**dict(options, **changes))

    def test_interruption_resumes_only_confirmed_observations(self):
        self.modes({"3": "wrong"})
        with self.assertRaisesRegex(ValueError, "Wrong case activation"):
            self.cached()
        self.modes({})
        calls = []
        result = self.cached(observe=calls.extend)
        self.assertEqual(result["reused"], [1])
        self.assertEqual([r["id"] for r in calls], [3])
        self.assertEqual(replay.verified(self.rows, result), 3)
        with patch.object(replay.runner, "attempt", side_effect=AssertionError):
            again = self.cached()
        self.assertEqual(again["reused"], [1, 3])
        self.assertEqual(again["detected"], result["detected"])
        for bad in ([2], [1, 1], [True]):
            with self.assertRaises(ValueError):
                replay.verified(self.rows, dict(again, reused=bad))

    def test_scope_and_full_package_manifests_are_required(self):
        self.assertFalse(self.cached()["reused"])
        self.assertFalse(self.cached(cache_key="new tools")["reused"])
        self.dependency.write_text("changed")
        self.assertFalse(self.cached()["reused"])
        self.dependency.write_text("original")
        self.assertEqual(self.cached()["reused"], [1, 3])
        manifest = deepcopy(self.pristine)
        manifest[-1]["sha256"] = "0" * 64
        with self.assertRaises(ValueError):
            self.cached(pristine=manifest)
        controls = [dict(t, passed=len(t["tests"])) for t in manifest]
        self.assertFalse(self.cached(pristine=manifest, controls=controls)["reused"])
        unused = self.work / "target/check"
        unused.write_text(unused.read_text() + "\n")
        self.assertFalse(self.cached()["reused"])

    def test_tampering_invalidates_the_specific_record_and_recovers(self):
        report = self.cached()
        # A structurally valid but unsigned modification must also force replay.
        original = report["detected"][0]
        forged = receipts.encode(dict(original, tried=original["tried"] + 1))
        for invalid in [forged, b"\xff"]:
            previous = receipts.encode(report["detected"][0])
            changed = self.conn.execute("UPDATE nodes SET key=? WHERE key=?", (invalid, previous))
            self.assertEqual(changed.rowcount, 1)
            self.conn.commit()
            report = self.cached()
            self.assertEqual(report["reused"], [3])
        self.assertEqual(self.cached()["reused"], [1, 3])
        rows = deepcopy(self.rows)
        rows[0]["replacement"] = "true"
        (self.work / "inventory.json").write_text(json.dumps(rows))
        self.assertEqual(self.cached()["reused"], [3])

    def test_unstable_binary_never_creates_a_checkpoint(self):
        executable = Path(self.unit["path"])
        original = executable.read_text()
        executable.write_text(original + '\n')
        calls = []

        def change(*args):
            if not calls:
                executable.write_text(original)
                calls.append(True)
            return self.attempt(*args)

        self.attempt = replay.runner.attempt
        with patch.object(replay.runner, "attempt", side_effect=change):
            with self.assertRaisesRegex(ValueError, "Changed Cargo executable"):
                self.cached()
        executable.write_text(original + '\n')
        self.assertFalse(self.cached()["reused"])


if __name__ == "__main__":
    unittest.main()
