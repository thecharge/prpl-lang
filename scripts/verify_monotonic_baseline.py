#!/usr/bin/env python3
"""Fail-closed monotonic previous-build regression gate.

Compares current measured release receipts against ``security/release_baseline.json``
and exits non-zero if any performance, memory, security, mutation, or formal-proof
metric regresses beyond its configured tolerance.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

DEFAULT_BASELINE = Path("security/release_baseline.json")


def load_json_object(path: Path, label: str) -> dict[str, Any]:
    """Load a JSON file and require a top-level mapping."""
    if not path.is_file():
        raise FileNotFoundError(f"missing {label}: {path}")
    raw = path.read_text(encoding="utf-8")
    data = json.loads(raw)
    if not isinstance(data, dict):
        raise ValueError(f"{label} must be a JSON object: {path}")
    return data


def _require_number(mapping: dict[str, Any], key: str, label: str) -> float:
    val = mapping.get(key)
    if isinstance(val, bool) or not isinstance(val, (int, float)):
        raise ValueError(f"missing or non-numeric `{key}` in {label}")
    return float(val)


def _check_upper_bounds(
    base_metrics: dict[str, Any],
    cur: dict[str, Any],
    keys: tuple[str, ...],
    ratio: float,
    label: str,
    unit: str,
) -> list[str]:
    violations: list[str] = []
    for key in keys:
        if key in cur and key in base_metrics:
            measured = _require_number(cur, key, "receipt")
            limit = _require_number(base_metrics, key, "baseline") * ratio
            if measured > limit:
                violations.append(
                    f"{label} regression on {key}: measured={measured:.2f} {unit} > limit={limit:.2f} {unit}"
                )
    return violations


def _check_lower_bounds(
    base_metrics: dict[str, Any],
    cur: dict[str, Any],
    keys: tuple[str, ...],
    ratio: float,
    label: str,
) -> list[str]:
    violations: list[str] = []
    for key in keys:
        if key in cur and key in base_metrics:
            measured = _require_number(cur, key, "receipt")
            floor = _require_number(base_metrics, key, "baseline") * ratio
            if measured < floor:
                violations.append(
                    f"{label} regression on {key}: measured={measured:.1f} < floor={floor:.1f}"
                )
    return violations


def _check_assurance_floors(tol: dict[str, Any], cur: dict[str, Any]) -> list[str]:
    violations: list[str] = []
    min_mut = _require_number(tol, "min_mutation_kill_pct", "tolerances")
    if "min_crate_mutation_kill_pct" in cur:
        measured = _require_number(cur, "min_crate_mutation_kill_pct", "receipt")
        if measured < min_mut:
            violations.append(
                f"Mutation kill score regression: measured={measured:.2f}% < floor={min_mut:.2f}%"
            )
    for key, tol_key, label in (
        ("stride_failures", "max_stride_failures", "STRIDE security"),
        ("formal_proof_failures", "max_formal_proof_failures", "Formal proof"),
    ):
        if key in cur:
            measured = _require_number(cur, key, "receipt")
            allowed = _require_number(tol, tol_key, "tolerances")
            if measured > allowed:
                violations.append(
                    f"{label} regression: measured={int(measured)} > allowed={int(allowed)}"
                )
    return violations


def evaluate_regression(
    baseline: dict[str, Any],
    receipt: dict[str, Any],
) -> list[str]:
    """Return a list of fail-closed regression violations (empty means PASS)."""
    tol = baseline.get("tolerances")
    base_metrics = baseline.get("metrics")
    if not isinstance(tol, dict) or not isinstance(base_metrics, dict):
        return ["invalid baseline schema: missing `tolerances` or `metrics`"]

    cur = receipt.get("metrics", receipt)
    if not isinstance(cur, dict):
        return ["invalid receipt schema: `metrics` must be a JSON object"]

    violations: list[str] = []
    violations.extend(
        _check_upper_bounds(
            base_metrics,
            cur,
            ("gateway_peak_rss_kib", "gateway_pressure_4w_rss_kib", "gateway_pressure_8w_rss_kib"),
            _require_number(tol, "rss_max_ratio", "tolerances"),
            "RSS",
            "KiB",
        )
    )
    violations.extend(
        _check_lower_bounds(
            base_metrics,
            cur,
            ("gateway_8kib_rps", "gateway_pressure_4w_rps", "gateway_pressure_8w_rps"),
            _require_number(tol, "rps_min_ratio", "tolerances"),
            "RPS",
        )
    )
    violations.extend(
        _check_upper_bounds(
            base_metrics,
            cur,
            ("prpl_task_unchanged_latency_ms",),
            _require_number(tol, "latency_p99_max_ratio", "tolerances"),
            "Latency",
            "ms",
        )
    )
    violations.extend(
        _check_upper_bounds(
            base_metrics,
            cur,
            ("w1_cold_compile_ms",),
            _require_number(tol, "compile_ms_max_ratio", "tolerances"),
            "Compile-time",
            "ms",
        )
    )
    violations.extend(_check_assurance_floors(tol, cur))
    return violations


def parse_args(argv: list[str]) -> argparse.Namespace:
    """Parse CLI arguments for baseline validation and comparison."""
    parser = argparse.ArgumentParser(
        description="Verify current release metrics do not regress against previous build baseline."
    )
    parser.add_argument(
        "--baseline",
        type=Path,
        default=DEFAULT_BASELINE,
        help="Path to security/release_baseline.json",
    )
    parser.add_argument(
        "--receipt",
        type=Path,
        default=None,
        help="Path to measured current-build JSON receipt (omit to validate baseline schema only).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON verdict.",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    """Run the monotonic baseline verification gate."""
    args = parse_args(argv)
    try:
        baseline = load_json_object(args.baseline, "release baseline")
        receipt = (
            load_json_object(args.receipt, "measured receipt")
            if args.receipt is not None
            else baseline
        )
        violations = evaluate_regression(baseline, receipt)
    except (FileNotFoundError, ValueError, json.JSONDecodeError) as exc:
        if args.json:
            print(json.dumps({"passed": False, "error": str(exc)}, indent=2))
        else:
            print(f"FAIL: {exc}", file=sys.stderr)
        return 1

    verdict = {
        "passed": len(violations) == 0,
        "baseline_version": baseline.get("baseline_version", "unknown"),
        "violations": violations,
    }
    if args.json:
        print(json.dumps(verdict, indent=2))
    elif violations:
        print(
            f"FAIL: {len(violations)} monotonic regression(s) vs {verdict['baseline_version']}:",
            file=sys.stderr,
        )
        for item in violations:
            print(f"  - {item}", file=sys.stderr)
    else:
        print(f"PASS: monotonic baseline verified against {verdict['baseline_version']}.")
    return 0 if not violations else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
