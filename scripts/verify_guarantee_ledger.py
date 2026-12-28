#!/usr/bin/env python3
"""Verify the machine-readable Guarantee Ledger (Task 9.2)."""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LEDGER = ROOT / "docs/guarantee_ledger.json"
REQUIRED_PILLARS = {
    "memory",
    "segmentation",
    "performance",
    "security",
    "efficiency",
}
REQUIRED_CATEGORIES = {
    "compile_time_safety",
    "validated_input",
    "runtime_checked",
    "bounded_sampling",
    "smt_proved",
    "target_unsupported",
}


def main() -> int:
    data = json.loads(LEDGER.read_text(encoding="utf-8"))
    pillars = data.get("pillars", {})
    missing_pillars = REQUIRED_PILLARS - set(pillars.keys())
    if missing_pillars:
        raise AssertionError(f"Missing 5 delivery pillars: {sorted(missing_pillars)}")
    for name, p in pillars.items():
        assert p.get("default_complexity") == "O(1)", (name, p)
        assert p.get("enforced_by"), (name, p)
    cats = data.get("categories", {})
    missing = REQUIRED_CATEGORIES - set(cats.keys())
    if missing:
        raise AssertionError(f"Missing guarantee ledger categories: {sorted(missing)}")
    # Verify bounded_sampling never claims PROVED and smt_proved requires PROVED
    bs = cats["bounded_sampling"]["guarantees"]
    assert bs and all(g.get("verdict") == "BOUNDED_PASS" for g in bs), bs
    sp = cats["smt_proved"]["guarantees"]
    assert sp and all(g.get("verdict") == "PROVED" for g in sp), sp
    # Verify browser messages expose distinct guarantee category badges
    msgs = (ROOT / "web/messages.js").read_text(encoding="utf-8")
    assert "BOUNDED_PASS" in msgs and "SMT PROVED" in msgs, "web/messages.js missing guarantee badges"
    print(f"PASS [9.2] Guarantee ledger verified ({len(cats)} categories, {sum(len(v['guarantees']) for v in cats.values())} guarantees)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
