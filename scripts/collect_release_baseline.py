#!/usr/bin/env python3
"""Collect release baseline metrics dynamically from policy ratchet rules.

Reads every ``metric_ratchet`` policy in ``policies/*.toml``, resolves each
rule's ``receipt_file`` and ``json_pointer`` (plus optional ``value_pointer``
and ``aggregate``), and updates ``security/release_baseline.json`` without
hardcoding metric names or threshold values.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import statistics
import sys
import tomllib
from typing import Any

DEFAULT_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_BASELINE = Path("security/release_baseline.json")
DEFAULT_POLICIES = Path("policies")


def resolve_pointer(doc: Any, pointer: str) -> Any:
    """Resolve an RFC 6901 JSON Pointer against a decoded JSON value."""
    if not pointer or pointer == "/":
        return doc
    cur = doc
    for raw_seg in pointer.lstrip("/").split("/"):
        seg = raw_seg.replace("~1", "/").replace("~0", "~")
        if isinstance(cur, dict) and seg in cur:
            cur = cur[seg]
        elif isinstance(cur, list):
            cur = cur[int(seg)]
        else:
            raise KeyError(f"pointer segment {seg!r} not found in {pointer}")
    return cur


def extract_metric(doc: Any, params: dict[str, Any]) -> float:
    """Extract a numeric metric value using a policy's pointer/aggregate spec."""
    target = resolve_pointer(doc, str(params["json_pointer"]))
    val_ptr = params.get("value_pointer")
    if isinstance(target, list):
        items = [resolve_pointer(el, str(val_ptr)) if val_ptr else el for el in target]
        nums = [float(x) for x in items if isinstance(x, (int, float)) and not isinstance(x, bool)]
        if not nums:
            raise ValueError("no numeric entries for aggregate")
        agg = str(params.get("aggregate", "median"))
        if agg == "min":
            return min(nums)
        if agg == "max":
            return max(nums)
        return float(statistics.median(nums))
    if isinstance(target, bool) or not isinstance(target, (int, float)):
        raise ValueError(f"expected numeric value at {params['json_pointer']}")
    return float(target)


def collect_policy_metrics(root: Path, policies_dir: Path) -> dict[str, tuple[float, str]]:
    """Return ``baseline_ref -> (measured_value, direction)`` from all policy packs."""
    collected: dict[str, tuple[float, str]] = {}
    for toml_path in sorted(policies_dir.glob("*.toml")):
        if toml_path.name == "example-experiment-overlay.toml":
            continue
        pack = tomllib.loads(toml_path.read_text(encoding="utf-8"))
        for rule in pack.get("policy", []):
            if rule.get("evaluator") != "metric_ratchet":
                continue
            ref = rule.get("baseline_ref")
            params = rule.get("params") or {}
            receipt_rel = params.get("receipt_file")
            if not ref or not receipt_rel or "json_pointer" not in params:
                continue
            receipt_path = root / str(receipt_rel)
            if not receipt_path.is_file():
                continue
            doc = json.loads(receipt_path.read_text(encoding="utf-8"))
            value = extract_metric(doc, params)
            direction = str(params.get("direction", "lower_is_better"))
            collected[str(ref)] = (round(value, 3), direction)
    return collected


def should_update(old: float | None, new: float, direction: str, monotonic: bool) -> bool:
    """Return True when ``new`` should replace ``old`` under the selected mode."""
    if old is None:
        return True
    if not monotonic:
        return True
    if direction == "higher_is_better":
        return new > old
    return new < old


def apply_collection(
    baseline: dict[str, Any],
    collected: dict[str, tuple[float, str]],
    *,
    monotonic: bool,
    version: str | None,
) -> tuple[dict[str, Any], dict[str, tuple[float | None, float]]]:
    """Return updated baseline copy and a map of changed keys."""
    updated = json.loads(json.dumps(baseline))
    metrics = updated.setdefault("metrics", {})
    changes: dict[str, tuple[float | None, float]] = {}
    for key, (val, direction) in sorted(collected.items()):
        old_raw = metrics.get(key)
        old = float(old_raw) if isinstance(old_raw, (int, float)) and not isinstance(old_raw, bool) else None
        if should_update(old, val, direction, monotonic) and old != val:
            metrics[key] = val
            changes[key] = (old, val)
    if version:
        updated["baseline_version"] = version
    if changes:
        updated["captured_at"] = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    return updated, changes


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Collect release baseline metrics from policy receipts.")
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--baseline", type=Path, default=DEFAULT_BASELINE)
    parser.add_argument("--policies", type=Path, default=DEFAULT_POLICIES)
    parser.add_argument("--version", type=str, default=None, help="Release version label for baseline_version")
    parser.add_argument(
        "--allow-regression",
        action="store_true",
        help="Replace baseline values even if worse (default: monotonic ratchet only).",
    )
    parser.add_argument("--write", action="store_true", help="Write updated baseline JSON to disk.")
    args = parser.parse_args(argv)

    root = args.root.resolve()
    baseline_path = args.baseline if args.baseline.is_absolute() else root / args.baseline
    policies_dir = args.policies if args.policies.is_absolute() else root / args.policies
    baseline = json.loads(baseline_path.read_text(encoding="utf-8"))
    collected = collect_policy_metrics(root, policies_dir)
    updated, changes = apply_collection(
        baseline,
        collected,
        monotonic=not args.allow_regression,
        version=args.version,
    )
    for key, (old, new) in sorted(changes.items()):
        print(f"{key}: {old} -> {new}")
    if not changes:
        print("No monotonic baseline updates needed.")
    if args.write and changes:
        baseline_path.write_text(json.dumps(updated, indent=2) + "\n", encoding="utf-8")
        print(f"Updated {baseline_path} ({len(changes)} metric(s)).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
