"""Tests for the whole-codebase 3-table UUID SQLite hypergraph and SQL gate packs."""

from io import StringIO
from pathlib import Path
from unittest.mock import patch
import json
import sys
import tempfile
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import hypergraph_db as hg


class HypergraphGateTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.db = Path(self.tmp.name) / "graph.sqlite"
        self.conn = hg.connect(self.db)

    def tearDown(self):
        self.conn.close()
        self.tmp.cleanup()

    def test_full_report_counts_include_findings_past_display_limits(self):
        for i in range(52):
            path = f"file:example_{i}.prpl"
            for category in ("idx:lint", "idx:security"):
                hg.add_hyperedge(self.conn, [category, "lang:prpl", "rule:test", path, "line:1"])
            hg.add_hyperedge(self.conn, ["idx:env_read", path])
        report = hg.build_unified_gates(self.conn)
        for key in ("lint_findings", "security_findings"):
            self.assertEqual(len({row["file"] for row in report[key]}), 52)
        self.assertEqual(len(report["unreviewed_env_files"]), 52)
        hg.add_hyperedge(self.conn, ["idx:reviewed_reader", "file:example_51.prpl"])
        after = hg.build_unified_gates(self.conn)
        self.assertEqual(len(after["unreviewed_env_files"]), 51)
        self.assertNotIn("file:example_51.prpl", after["unreviewed_env_files"])

    def test_exact_three_table_uuid_schema_with_zero_extra_columns(self):
        tables = {
            r[0] for r in self.conn.execute("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'").fetchall()
        }
        self.assertEqual(tables, {"nodes", "edges", "incidence"})
        self.assertEqual([(r[1], r[2]) for r in self.conn.execute("PRAGMA table_info(nodes)").fetchall()], [("id", "TEXT"), ("key", "BLOB")])
        self.assertEqual([(r[1], r[2]) for r in self.conn.execute("PRAGMA table_info(edges)").fetchall()], [("id", "TEXT"), ("samples", "INTEGER"), ("total_ns", "INTEGER")])
        self.assertEqual([(r[1], r[2]) for r in self.conn.execute("PRAGMA table_info(incidence)").fetchall()], [("edge_id", "TEXT"), ("node_id", "TEXT"), ("position", "INTEGER")])
        eid = hg.add_hyperedge(self.conn, ["idx:file", "lang:prpl", "unit:examples", "file:a.prpl", "loc_bucket:ok"])
        self.assertEqual(uuid.UUID(eid).version, 7)
        for (nid,) in self.conn.execute("SELECT id FROM nodes").fetchall():
            self.assertEqual(uuid.UUID(nid).version, 7)

    def test_lint_security_complexity_prose_and_mutation_plan_are_pure_sql_queries(self):
        work = Path(self.tmp.name) / "repo"
        work.mkdir()
        samples = {
            "rust": ("crates/a/src/lib.rs", "pub fn bad(x: i64) -> i64 {\n    if x > 0 { todo!() }\n    return x;\n}\n"),
            "c11": ("runtime/c11/r.c", "int f(int x) {\n    if (x >= 0) return x;\n    return 0;\n}\n"),
            "prpl": ("examples/e/main.prpl", "fn calc(x: int): int {\n    if x > 0 { return x }\n    return 0\n}\n"),
            "python": ("scripts/s.py", "def run():\n    v = os.environ['X']\n    return subprocess.run('ls', shell=True)\n"),
            "js": ("web/app.mjs", "export function f(x: any) {\n    return eval(x);\n}\n"),
            "shell": ("scripts/s.sh", "go() {\n    if true; then echo 1; fi\n}\n"),
        }
        for lang, (rel, code) in samples.items():
            p = work / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(code)
            hg.index_source_file(self.conn, lang, hg.owner_unit(rel), p, rel)
        doc = work / "docs/g.md"
        doc.parent.mkdir(parents=True, exist_ok=True)
        doc.write_text("One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty twentyone.\n")
        hg.index_doc_prose(self.conn, doc, "docs/g.md")
        self.conn.commit()

        summary = hg.build_unified_gates(self.conn)
        self.assertEqual({r["lang"] for r in summary["languages"]}, {"lang:rust", "lang:c11", "lang:prpl", "lang:python", "lang:js", "lang:shell"})
        lint_rules = {r["rule"] for r in summary["lint_findings"]}
        self.assertTrue({"rule:todo_macro", "rule:shell_true", "rule:js_eval", "rule:ts_any"}.issubset(lint_rules))
        self.assertEqual(summary["prose_over_20_words"], 1)
        self.assertEqual(summary["unreviewed_env_files"], ["file:scripts/s.py"])
        self.assertTrue(any(r["sites"] > 0 for r in summary["mutation_batch_plan"]))

    def test_formal_verification_surfaces_indexed_by_solver_and_polarity(self):
        hg.index_formal_suites(self.conn, ROOT)
        self.conn.commit()
        summary = hg.build_unified_gates(self.conn)
        solvers = {r["solver"] for r in summary["formal_by_solver"]}
        self.assertEqual(solvers, {"solver:cbmc", "solver:alive2_smt", "solver:quint", "solver:z3_cvc5_carcara"})
        self.assertTrue(any(r["polarity"] == "polarity:negative" for r in summary["formal_by_solver"]))

    def test_recursive_cte_isolates_affected_crates_on_c_src_change(self):
        hg.add_hyperedge(self.conn, ["idx:file", "lang:c11", "crate:c", "file:crates/c/c_src/rt.c", "loc_bucket:ok"])
        hg.add_hyperedge(self.conn, ["idx:dep", "crate:b", "crate:c"])
        hg.add_hyperedge(self.conn, ["idx:dep", "crate:a", "crate:b"])
        hg.add_hyperedge(self.conn, ["idx:file", "lang:rust", "crate:other", "file:crates/other/src/lib.rs", "loc_bucket:ok"])
        self.conn.commit()
        affected = set(hg.query_affected(self.conn, ["file:crates/c/c_src/rt.c"]))
        self.assertEqual(affected, {"file:crates/c/c_src/rt.c", "crate:c", "crate:b", "crate:a"})
        self.assertNotIn("crate:other", affected)

    def test_execution_times_survive_reindex_and_failed_writes(self):
        surface = "run:mutation_bundle"
        package = "crate:prpl-demo"
        hg.add_hyperedge(self.conn, ["idx:dep", package, "crate:old"])
        self.conn.commit()
        hg.record_execution_edge(self.db, surface, package, 789, 11, "cached")
        hg.record_execution_edge(self.db, "run:release_stage", "stage:deep", 456, 1, "error")
        self.conn.execute("CREATE TRIGGER blocked BEFORE INSERT ON incidence BEGIN SELECT RAISE(ABORT, 'blocked'); END")
        with self.assertRaisesRegex(hg.sqlite3.IntegrityError, "blocked"), patch("sys.stderr", new_callable=StringIO) as errors:
            hg.record_execution_edge(self.db, surface, "crate:lost", 10)
        self.assertIn("blocked", errors.getvalue())
        self.assertFalse(hg.node_id_of(self.conn, "crate:lost"))
        self.conn.execute("DROP TRIGGER blocked")
        hg.record_execution_edge(self.db, surface, package, 123, 7, "ok")
        with patch.object(hg.subprocess, "check_output", side_effect=[b'{"packages":[]}', ""]), \
                patch.object(hg, "index_policies_and_lang_defs"):
            hg.index_whole_codebase(self.conn, Path(self.tmp.name))
        self.assertFalse(hg.node_id_of(self.conn, "crate:old"))
        self.assertEqual(hg.query_by_node(self.conn, surface, [1, 2]),
                         [(package, "status:cached", 11, 789), (package, "status:ok", 7, 123)])
        self.assertEqual(hg.query_by_node(self.conn, "run:release_stage", [1, 2]),
                         [("stage:deep", "status:error", 1, 456)])

    def test_workspace_dev_and_build_dependencies_invalidate_mutations(self):
        packages = [
            dict(name="app", dependencies=[dict(name="fixture", kind="dev"), dict(name="builder", kind="build")]),
            dict(name="fixture", dependencies=[dict(name="app", kind=None)]),
            dict(name="builder", dependencies=[]),
        ]
        root = Path(self.tmp.name)
        with patch.object(hg.subprocess, "check_output", side_effect=[json.dumps(dict(packages=packages)), ""]), \
                patch.object(hg, "index_policies_and_lang_defs"):
            hg.index_whole_codebase(self.conn, root)
        for package in ("fixture", "builder"):
            source = root / "crates" / package / "src/lib.rs"
            source.parent.mkdir(parents=True)
            source.write_text("before")
            digest = hg.crate_closure_digest(self.conn, "app", root)
            source.write_text("after")
            self.assertNotEqual(digest, hg.crate_closure_digest(self.conn, "app", root))
            self.assertIn("crate:app", hg.query_affected(self.conn, ["crate:" + package]))
            source.write_text("before")
            self.assertEqual(digest, hg.crate_closure_digest(self.conn, "app", root))

    def test_csv_header_validation_rejects_bad_headers(self):
        bad = Path(self.tmp.name) / "bad.csv"
        bad.write_text("wrong,headers\n1,2\n")
        with self.assertRaisesRegex(ValueError, "missing required CSV headers"):
            hg.read_csv_checked(bad, {"source", "access", "occurrences"})


if __name__ == "__main__":
    unittest.main()
