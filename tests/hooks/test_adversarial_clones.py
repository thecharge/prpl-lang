"""Adversarial semantic clone precision/recall evaluation (Task 8.9)."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
ADVERSARIAL = {
    "adv_changed_op",
    "adv_reused_id",
    "adv_alias_side_effect",
    "adv_reordered_stmts",
}


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


def fn_name(member_key):
    return member_key.rsplit("::", 1)[-1]


class AdversarialCloneTests(unittest.TestCase):
    def test_exact_gates_have_zero_false_safe_rate(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            src_dir = root / "src"
            src_dir.mkdir()
            (src_dir / "corpus.prpl").write_text(
                asset_text("hooks/test_adversarial_clones/corpus.prpl"),
                encoding="utf-8",
            )
            idx = subprocess.run(
                [str(CLI), "graph", "index", "--json"],
                cwd=root,
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertEqual(idx.returncode, 0)
            clones = subprocess.run(
                [str(CLI), "graph", "clones", "--json", "--min-sim", "0.80"],
                cwd=root,
                capture_output=True,
                text=True,
                check=True,
            )
            groups = json.loads(clones.stdout)

        self.assertIsInstance(groups, list)
        self.assertGreater(len(groups), 0)
        for g in groups:
            self.assertIn("scanned_functions", g)
            self.assertFalse(g.get("truncated", True))

        exact_groups = [
            {fn_name(m) for m in g["members"]}
            for g in groups
            if g.get("kind") in ("type1", "type2")
        ]
        base_group = next((g for g in exact_groups if "base_score" in g), set())
        self.assertIn("clone_type1_exact", base_group)
        self.assertIn("clone_type2_alpha", base_group)

        # 0% false-safe rate: NO adversarial non-clone may appear in any exact Type-1/Type-2 group.
        false_safe = [g & ADVERSARIAL for g in exact_groups if g & ADVERSARIAL]
        self.assertEqual(false_safe, [], f"False-safe exact clone grouping: {false_safe}")

        tp = len({"base_score", "clone_type1_exact", "clone_type2_alpha"} & base_group)
        fp = len(base_group & ADVERSARIAL)
        precision = tp / (tp + fp)
        recall = tp / 3.0
        self.assertEqual(precision, 1.0)
        self.assertEqual(recall, 1.0)


if __name__ == "__main__":
    unittest.main()
