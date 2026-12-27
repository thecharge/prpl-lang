"""Replay histories can change test order, never the required observations."""

from contextlib import closing
from copy import deepcopy
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import hypergraph_db as graph
import mutation_cargo_graph as cargo
from release_receipts import fingerprint


def replacement(number):
    return dict(name=f"change {number}", file="crates/app/src/lib.rs", package="app",
                replacement="false", span={"start": {"line": number, "column": 1}})


def detection(number, target="app/test/launch", test="run::ok", seconds=0.01):
    clean = dict(activated=False, failures=[], seconds=0.001)
    killed = dict(activated=True, failures=[test], seconds=0.001)
    return dict(id=number, name=f"change {number}", target=target, sha256="a" * 64, test=test,
                baseline=clean, trial=killed, confirmation=killed, recovery=clean, seconds=seconds, tried=1)


class CargoGraphTests(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(graph, "ROOT", root))
        self.enterContext(patch.object(graph, "DEFAULT_DB", root / "graph.sqlite"))
        self.conn = self.enterContext(closing(graph.connect(graph.DEFAULT_DB)))
        self.rows = [replacement(1), replacement(2)]
        self.dependency = root / "crates/dep/src/lib.rs"
        self.dependency.parent.mkdir(parents=True)
        self.dependency.write_text("original")
        graph.add_hyperedge(self.conn, ["idx:dep", "crate:app", "crate:dep"])
        self.conn.commit()

    def edges(self):
        return graph.query_by_node(self.conn, cargo.SURFACE, range(7))

    def test_exact_row_and_transitive_dependency_then_recovery(self):
        history = {"old": {"8": {"x": ("legacy", "case")}}}
        memo = {}
        with patch.object(graph, "crate_closure_digest", wraps=graph.crate_closure_digest) as digest:
            self.assertEqual(cargo.learn(self.rows, history, closures=memo), history)
            self.assertEqual(cargo.record(self.rows, [detection(1)], closures=memo), 1)
            self.assertEqual(digest.call_count, 1)
        self.assertEqual(self.edges(), [(
            "run:cargo_replay", "crate:app", "status:ok", "row:" + fingerprint(self.rows[0]),
            "closure:" + memo["app"], "target:app/test/launch", "test:run::ok", 1, 10_000_000)])
        expected = deepcopy(history)
        expected["row:" + fingerprint(self.rows[0])] = ("app::launch", "run::ok")
        self.assertEqual(cargo.learn(self.rows, history), expected)
        self.assertEqual(set(history), {"old"})
        changed = deepcopy(self.rows)
        changed[0]["span"]["start"]["column"] = 4
        self.assertEqual(cargo.learn(changed, history), history)
        self.dependency.write_text("changed")
        self.assertEqual(cargo.learn(self.rows, history), history)
        self.dependency.write_text("original")
        self.assertEqual(cargo.learn(self.rows, history), expected)

    def test_unconfirmed_or_duplicate_results_roll_back_and_recover(self):
        for bad in (detection(1), detection(2, "other/test/launch"), dict(detection(2), id=True),
                    dict(detection(2), seconds=0), dict(detection(2), recovery=detection(2)["trial"])):
            with self.assertRaises(ValueError):
                cargo.record(self.rows, [detection(1), bad])
            self.assertEqual(self.edges(), [])
        self.assertEqual(cargo.record(self.rows, [detection(1), detection(2)]), 2)

    def test_only_successful_unambiguous_names_can_guide_scheduling(self):
        cargo.record(self.rows, [detection(1, "app/bin/cli"), detection(2, "app/lib/app")])
        cargo.record(self.rows, [detection(2, "app/bin/helper", seconds=0.03)])
        first, second = ("row:" + fingerprint(row) for row in self.rows)
        expected = {first: ("app::bin/cli", "run::ok"), second: ("app", "run::ok")}
        self.assertEqual(cargo.learn(self.rows, {}), expected)
        duplicate = dict(self.rows[0], name="other", span={"start": {"line": 1, "column": 4}})
        self.assertEqual(cargo.learn([self.rows[0], duplicate], {}), {first: expected[first]})
        self.conn.execute("UPDATE nodes SET key=? WHERE key=?", (b"status:error", b"status:ok"))
        self.conn.commit()
        self.assertEqual(cargo.learn(self.rows, {}), {})

    def test_reindex_preserves_observations_and_replaces_static_dependencies(self):
        cargo.record(self.rows, [detection(1)])
        edges = self.edges()
        with patch.object(graph.subprocess, "check_output", side_effect=[b'{"packages":[]}', ""]), \
                patch.object(graph, "index_policies_and_lang_defs"):
            graph.index_whole_codebase(self.conn, graph.ROOT)
        self.assertEqual(self.edges(), edges)
        self.assertFalse(graph.node_id_of(self.conn, "crate:dep"))
        self.assertEqual(cargo.learn(self.rows, {}), {})


if __name__ == "__main__":
    unittest.main()
