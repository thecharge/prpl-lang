"""Generate nested stage receipts without running release commands."""

import json
from unittest.mock import patch

from release_graph import snapshot, validate
from release_stages import record


def rehearsal(folder, revision, owner, data=None, reorder=False):
    data = data or snapshot()
    graph = validate(data)
    outer = folder / "stages.json"
    inner = folder / "distribution.json"
    stages = list(graph["dist"])
    checks = list(graph["check"])
    if reorder:
        a, b = stages.index("dist.benchmarks"), stages.index("dist.pages")
        stages[a], stages[b] = stages[b], stages[a]
        checks[0], checks[1] = checks[1], checks[0]
    with patch("release_stages.snapshot", return_value=data):
        for name in graph["run"]:
            record(outer, revision, name, 0, [], owner)
            if name == "run.distribution":
                for stage in stages:
                    record(inner, revision, stage, 0, [], owner)
                record(inner, revision, None, 0, [], owner)
        record(outer, revision, None, 0, [], owner)
    summary = [dict(stage=name, reused=False, elapsed_ns=123) for name in checks]
    rows = [dict(row, exit=0, owner=owner) for row in summary]
    (folder / "checks.jsonl").write_text("".join(json.dumps(row) + "\n" for row in rows))
    (folder / "check-summary.jsonl").write_text("".join(json.dumps(row) + "\n" for row in summary))
    (folder / "exit-codes").write_text("0\n" * len(summary))
    (folder / "selection.json").write_text(json.dumps({"exclude_tests": [], "bench_mode": "all"}))
