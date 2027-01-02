#!/usr/bin/env python3
"""Isolated release rehearsal harness and §9 timing verdict collector.

Implements PRPL 20-minute release plan Items 10 & 11:
- Executes isolated local rehearsal scenarios without touching live publication endpoints
- Records unique run_id, commit, stage_seconds, total_seconds, budget_seconds,
  deadline_met, median_s, worst_s, and every failure (never dropping slow/failed attempts)
- Evaluates the §9 decision rule (honestly labeling local rehearsals as 'unproven')
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
import time
import uuid

import yaml

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT / "scripts") not in sys.path:
    sys.path.insert(0, str(ROOT / "scripts"))

import release_budget  # noqa: E402
import release_cleanup  # noqa: E402
import release_schedule  # noqa: E402

DOC_ONLY_BLOCKED_RE = re.compile(
    r"^(crates/|runtime/|scripts/|packaging/|examples/prpl_task/|web/|\.github/|Cargo\.toml|Cargo\.lock|Taskfile\.yml)"
)


def _utc_now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _git_head(root: Path) -> str:
    proc = subprocess.run(["git", "rev-parse", "HEAD"], cwd=root, capture_output=True, text=True)
    return proc.stdout.strip() if proc.returncode == 0 else "unknown"


def _read_version(root: Path) -> str:
    vpath = root / "VERSION"
    return vpath.read_text(encoding="utf-8").strip() if vpath.is_file() else "0.0.0"


def _sha256_bytes(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _check_taskfile_schedule_parity(root: Path) -> None:
    doc = yaml.safe_load((root / "Taskfile.yml").read_text(encoding="utf-8"))
    tasks = doc["tasks"]
    taskfile_waves = (
        tuple(tasks["verify-wave-1"]["deps"]),
        tuple(tasks["verify-wave-2a"]["deps"]),
        tuple(tasks["verify-wave-2b"]["deps"]),
        ("gate-perf",),
    )
    schedule_waves = tuple(wave for wave, _ in release_schedule.GATE_EXECUTION_WAVES)
    if taskfile_waves != schedule_waves:
        raise RuntimeError(f"Taskfile/schedule wave drift: {taskfile_waves} != {schedule_waves}")


def _scenario_warm_unchanged(root: Path, commit: str, budget_seconds: int) -> dict:
    run_id = f"rehearsal-warm-{uuid.uuid4().hex[:8]}"
    budget = release_budget.ReleaseBudgetTracker(total_budget_s=budget_seconds)
    scratch_root = Path(tempfile.mkdtemp(prefix="prpl-rehearsal-warm-"))
    ownership: release_cleanup.ReleaseRunOwnership | None = None
    failure_reason: str | None = None
    outcome = "success"
    cleanup_proof: dict = {"status": "clean", "owned_leftovers": 0, "disk_delta_bytes": 0}
    try:
        with budget.stage("preflight"):
            release_cleanup.preflight_resources(
                root,
                run_clean_verify=True,
                active_manifests_dir=scratch_root,
                candidate_scratch_dir=scratch_root / run_id,
                strict=True,
            )
            ownership = release_cleanup.ReleaseRunOwnership(root, run_id=run_id, scratch_root=scratch_root)
            _check_taskfile_schedule_parity(root)
        with budget.stage("package_and_rehearsal"):
            release_cleanup.run_source_preflight(root)
    except (SystemExit, Exception) as exc:
        outcome = "failure"
        failure_reason = str(exc)
    finally:
        with budget.stage("final_cleanup"):
            if ownership is not None:
                cleanup_proof = ownership.cleanup(outcome)
        if scratch_root.is_dir():
            try:
                scratch_root.rmdir()
            except OSError:
                pass

    elapsed = round(budget.elapsed_seconds(), 4)
    passed = failure_reason is None and cleanup_proof["status"] == "clean"
    return {
        "scenario": "warm_unchanged",
        "run_id": run_id,
        "commit": commit,
        "status": "passed" if passed else "failed",
        "expected_fault_caught": False,
        "stage_seconds": budget.summary()["stage_elapsed_s"],
        "total_seconds": elapsed,
        "budget_seconds": budget_seconds,
        "deadline_met": passed and elapsed < budget_seconds,
        "cleanup_proof": cleanup_proof,
        "failure_reason": failure_reason,
    }


def _scenario_doc_only_scope(root: Path, commit: str, budget_seconds: int) -> dict:
    run_id = f"rehearsal-docscope-{uuid.uuid4().hex[:8]}"
    budget = release_budget.ReleaseBudgetTracker(total_budget_s=budget_seconds)
    failure_reason: str | None = None
    try:
        with budget.stage("preflight"):
            doc_files = ["docs/guide.md", "README.md", "site/index.html"]
            code_files = ["docs/guide.md", "crates/prpl-cli/src/main.rs"]
            doc_blocked = [f for f in doc_files if DOC_ONLY_BLOCKED_RE.match(f)]
            code_blocked = [f for f in code_files if DOC_ONLY_BLOCKED_RE.match(f)]
            if doc_blocked:
                raise RuntimeError(f"Doc-only scope wrongly blocked: {doc_blocked}")
            if not code_blocked:
                raise RuntimeError("Doc-only scope failed to escalate compiler source change")
    except Exception as exc:
        failure_reason = str(exc)

    elapsed = round(budget.elapsed_seconds(), 4)
    passed = failure_reason is None and elapsed < 120.0
    return {
        "scenario": "doc_only_scope",
        "run_id": run_id,
        "commit": commit,
        "status": "passed" if passed else "failed",
        "expected_fault_caught": False,
        "stage_seconds": budget.summary()["stage_elapsed_s"],
        "total_seconds": elapsed,
        "budget_seconds": budget_seconds,
        "deadline_met": passed and elapsed < budget_seconds,
        "cleanup_proof": {"status": "clean", "owned_leftovers": 0, "disk_delta_bytes": 0},
        "failure_reason": failure_reason,
    }


def _scenario_fault_missing_base(root: Path, commit: str, budget_seconds: int) -> dict:
    run_id = f"rehearsal-missing-base-{uuid.uuid4().hex[:8]}"
    budget = release_budget.ReleaseBudgetTracker(total_budget_s=budget_seconds)
    fault_caught = False
    failure_reason: str | None = None
    try:
        with budget.stage("preflight"):
            missing_ref = f"refs/heads/nonexistent-prpl-rehearsal-{uuid.uuid4().hex[:8]}"
            proc = subprocess.run(
                ["git", "rev-parse", "--verify", "--quiet", missing_ref],
                cwd=root,
                capture_output=True,
                text=True,
            )
            if proc.returncode != 0:
                fault_caught = True
            else:
                failure_reason = f"Missing base ref unexpectedly resolved: {missing_ref}"
    except Exception as exc:
        failure_reason = str(exc)

    elapsed = round(budget.elapsed_seconds(), 4)
    passed = fault_caught and failure_reason is None
    return {
        "scenario": "fault_missing_base",
        "run_id": run_id,
        "commit": commit,
        "status": "passed" if passed else "failed",
        "expected_fault_caught": fault_caught,
        "stage_seconds": budget.summary()["stage_elapsed_s"],
        "total_seconds": elapsed,
        "budget_seconds": budget_seconds,
        "deadline_met": passed and elapsed < budget_seconds,
        "cleanup_proof": {"status": "clean", "owned_leftovers": 0, "disk_delta_bytes": 0},
        "failure_reason": failure_reason,
    }


def _scenario_fault_timeout(root: Path, commit: str, budget_seconds: int) -> dict:
    run_id = f"rehearsal-timeout-{uuid.uuid4().hex[:8]}"
    outer_start = time.monotonic()
    fault_caught = False
    failure_reason: str | None = None
    cleanup_proof: dict = {"status": "incomplete", "owned_leftovers": 1, "disk_delta_bytes": 0}
    with tempfile.TemporaryDirectory(prefix="prpl-rehearsal-timeout-") as td:
        work = Path(td)
        sentinel = work / "unrelated-sentinel.txt"
        sentinel.write_text("do-not-touch-timeout-sentinel\n", encoding="utf-8")
        sentinel_sha = _sha256_bytes(sentinel)
        ownership = release_cleanup.ReleaseRunOwnership(root, run_id=run_id, scratch_root=work / "runs")
        late_marker = ownership.scratch_dir / "late-after-timeout.txt"
        tight_budget = release_budget.ReleaseBudgetTracker(total_budget_s=1200)
        tight_budget.record_stage("publish", 44.7)
        try:
            with tight_budget.stage("publish"):
                release_budget.run_bounded(
                    tight_budget,
                    ["sh", "-c", f"sleep 1.5 && touch '{late_marker}'"],
                    cwd=work,
                )
            failure_reason = "Timeout fault was not enforced by run_bounded"
        except SystemExit:
            fault_caught = True
        finally:
            cleanup_proof = ownership.cleanup("timeout")

        if late_marker.exists():
            failure_reason = "Command executed after timeout deadline"
        elif not sentinel.is_file() or _sha256_bytes(sentinel) != sentinel_sha:
            failure_reason = "Unrelated sentinel was modified or removed during timeout cleanup"

    elapsed = round(time.monotonic() - outer_start, 4)
    passed = fault_caught and failure_reason is None and cleanup_proof["status"] == "clean"
    return {
        "scenario": "fault_timeout",
        "run_id": run_id,
        "commit": commit,
        "status": "passed" if passed else "failed",
        "expected_fault_caught": fault_caught,
        "stage_seconds": {"fault_timeout_probe": elapsed},
        "total_seconds": elapsed,
        "budget_seconds": budget_seconds,
        "deadline_met": passed and elapsed < budget_seconds,
        "cleanup_proof": cleanup_proof,
        "failure_reason": failure_reason,
    }


def _scenario_fault_failed_cleanup_sentinel(root: Path, commit: str, budget_seconds: int) -> dict:
    run_id = f"rehearsal-sentinel-{uuid.uuid4().hex[:8]}"
    started = time.monotonic()
    fault_caught = False
    failure_reason: str | None = None
    cleanup_proof: dict = {"status": "incomplete", "owned_leftovers": 1, "disk_delta_bytes": 0}
    with tempfile.TemporaryDirectory(prefix="prpl-rehearsal-sentinel-") as td:
        work = Path(td)
        sentinel = work / "unrelated-sentinel.txt"
        sentinel.write_text("unrelated-agent-work-keep-intact\n", encoding="utf-8")
        sentinel_sha = _sha256_bytes(sentinel)

        ownership = release_cleanup.ReleaseRunOwnership(root, run_id=run_id, scratch_root=work / "runs")
        owned_file = ownership.scratch_dir / "ephemeral.tmp"
        owned_file.write_text("owned-scratch\n", encoding="utf-8")
        ownership.register_path(owned_file)

        # Verify protected paths cannot be registered into ownership manifest.
        try:
            ownership.register_path(root / "target" / "qualification")
            failure_reason = "Ownership allowed registering protected qualification directory"
        except ValueError:
            fault_caught = True

        cleanup_proof = ownership.cleanup("failure")
        if owned_file.exists() or ownership.scratch_dir.exists():
            failure_reason = "Owned scratch path was not removed during failure cleanup"
        elif not sentinel.is_file() or _sha256_bytes(sentinel) != sentinel_sha:
            failure_reason = "Unrelated sentinel was altered during failure cleanup"

    elapsed = round(time.monotonic() - started, 4)
    passed = fault_caught and failure_reason is None and cleanup_proof["status"] == "clean"
    return {
        "scenario": "fault_failed_cleanup_sentinel",
        "run_id": run_id,
        "commit": commit,
        "status": "passed" if passed else "failed",
        "expected_fault_caught": fault_caught,
        "stage_seconds": {"fault_cleanup_sentinel_probe": elapsed},
        "total_seconds": elapsed,
        "budget_seconds": budget_seconds,
        "deadline_met": passed and elapsed < budget_seconds,
        "cleanup_proof": cleanup_proof,
        "failure_reason": failure_reason,
    }


def _classify_verdict(
    *,
    all_passed: bool,
    within_budget: bool,
    is_rehearsal: bool,
    partially_live_endpoints: list[str] | None,
) -> str:
    if partially_live_endpoints:
        return "partially_live"
    if not all_passed:
        return "blocked"
    if not within_budget:
        return "complete_but_late"
    return "unproven" if is_rehearsal else "qualified_within_target"


def aggregate_timing_verdict(
    records: list[dict],
    *,
    budget_seconds: int = release_budget.TOTAL_RELEASE_BUDGET_SECONDS,
    is_rehearsal: bool = True,
    partially_live_endpoints: list[str] | None = None,
) -> dict:
    """Aggregate all timing attempts without ever dropping slow or failed runs."""
    if not records:
        raise ValueError("aggregate_timing_verdict requires at least one record")
    totals = [float(r["total_seconds"]) for r in records]
    failures = [
        {
            "run_id": r.get("run_id"),
            "scenario": r.get("scenario"),
            "total_seconds": r.get("total_seconds"),
            "failure_reason": r.get("failure_reason") or "failed",
        }
        for r in records
        if r.get("status") != "passed" or not r.get("deadline_met", False)
    ]
    median_s = round(statistics.median(totals), 4)
    worst_s = round(max(totals), 4)
    total_s = round(sum(totals), 4)
    all_passed = all(r.get("status") == "passed" for r in records)
    within_budget = worst_s < budget_seconds and total_s < budget_seconds
    verdict = _classify_verdict(
        all_passed=all_passed,
        within_budget=within_budget,
        is_rehearsal=is_rehearsal,
        partially_live_endpoints=partially_live_endpoints,
    )

    p95_s: float | None = None
    if len(totals) >= 5:
        sorted_totals = sorted(totals)
        idx = min(len(sorted_totals) - 1, int(round(0.95 * (len(sorted_totals) - 1))))
        p95_s = round(sorted_totals[idx], 4)

    return {
        "attempts_total": len(records),
        "attempts_failed": len(failures),
        "failures": failures,
        "median_s": median_s,
        "worst_s": worst_s,
        "p95_s": p95_s,
        "total_seconds": total_s,
        "budget_seconds": budget_seconds,
        "deadline_met": all_passed and within_budget,
        "verdict": verdict,
    }


def run_local_rehearsal(
    root: Path = ROOT,
    *,
    budget_seconds: int = release_budget.TOTAL_RELEASE_BUDGET_SECONDS,
) -> dict:
    """Execute all isolated local §9 rehearsal scenarios and return the verdict ledger."""
    commit = _git_head(root)
    version = _read_version(root)
    run_id = f"prpl-rehearsal-{datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ')}-{uuid.uuid4().hex[:8]}"
    scenarios = [
        _scenario_warm_unchanged(root, commit, budget_seconds),
        _scenario_doc_only_scope(root, commit, budget_seconds),
        _scenario_fault_missing_base(root, commit, budget_seconds),
        _scenario_fault_timeout(root, commit, budget_seconds),
        _scenario_fault_failed_cleanup_sentinel(root, commit, budget_seconds),
    ]
    summary = aggregate_timing_verdict(scenarios, budget_seconds=budget_seconds, is_rehearsal=True)
    stage_totals: dict[str, float] = {}
    for rec in scenarios:
        for stage_name, secs in (rec.get("stage_seconds") or {}).items():
            stage_totals[stage_name] = round(stage_totals.get(stage_name, 0.0) + float(secs), 4)

    return {
        "schema_version": 1,
        "mode": "local",
        "is_rehearsal": True,
        "run_id": run_id,
        "commit": commit,
        "tag": f"v{version}",
        "timestamp_utc": _utc_now(),
        "stage_seconds": stage_totals,
        "scenarios": scenarios,
        **summary,
    }


def _parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", choices=("local",), default="local", help="Rehearsal mode (isolated local only).")
    parser.add_argument("--budget-seconds", type=int, default=release_budget.TOTAL_RELEASE_BUDGET_SECONDS)
    parser.add_argument("--out", metavar="PATH", help="Write JSON timing verdict report to PATH.")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    report = run_local_rehearsal(ROOT, budget_seconds=args.budget_seconds)
    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.out:
        out_path = Path(args.out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(rendered, encoding="utf-8")
        print(
            f"Rehearsal verdict ({report['verdict']}): {report['attempts_total']} scenarios, "
            f"{report['attempts_failed']} failed, total={report['total_seconds']}s, "
            f"median={report['median_s']}s, worst={report['worst_s']}s -> {out_path}"
        )
    else:
        print(rendered, end="")
    return 0 if report["attempts_failed"] == 0 and report["deadline_met"] else 1


if __name__ == "__main__":
    sys.exit(main())
