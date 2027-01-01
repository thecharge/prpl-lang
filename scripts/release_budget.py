#!/usr/bin/env python3
"""Twenty-minute (1,200 s) end-to-end release budget clock and stage accounting.

Enforces a single monotonic parent deadline across preflight, local qualification,
remote verification, publication, live checks, post-tag audit, and final cleanup.
"""

from __future__ import annotations

import time

TOTAL_RELEASE_BUDGET_SECONDS = 1200
CLEANUP_RESERVE_SECONDS = 60

RELEASE_STAGE_BUDGETS: tuple[tuple[str, int], ...] = (
    ("preflight", 30),
    ("mutations_and_tests", 300),
    ("package_and_rehearsal", 180),
    ("perf_policy_seal", 60),
    ("remote_verification", 360),
    ("publish", 45),
    ("live_verify", 45),
    ("post_tag_audit", 90),
    ("final_cleanup", 60),
    ("reserve", 30),
)

STAGE_BUDGET_MAP: dict[str, int] = dict(RELEASE_STAGE_BUDGETS)

MILESTONE_TARGETS: dict[str, int] = {
    "locally_qualified": 570,
    "live_and_verified": 1020,
    "release_complete": 1200,
}


class ReleaseBudgetTracker:
    """Monotonic wall-clock tracker for the 20-minute full release deadline."""

    def __init__(self, total_budget_s: int = TOTAL_RELEASE_BUDGET_SECONDS, started_at: float | None = None) -> None:
        if total_budget_s <= 0:
            raise ValueError("total_budget_s must be positive")
        self.total_budget_s = total_budget_s
        self.started_at = time.monotonic() if started_at is None else started_at
        self.stages: dict[str, float] = {}

    def elapsed_seconds(self, now: float | None = None) -> float:
        current = time.monotonic() if now is None else now
        return max(0.0, current - self.started_at)

    def remaining_seconds(self, now: float | None = None, *, reserve_cleanup: bool = True) -> float:
        reserve = CLEANUP_RESERVE_SECONDS if reserve_cleanup else 0
        return self.total_budget_s - reserve - self.elapsed_seconds(now)

    def effective_stage_sla(
        self,
        stage: str,
        requested_sla: int,
        now: float | None = None,
        *,
        reserve_cleanup: bool = True,
    ) -> int:
        """Compute fail-closed integer SLA seconds for a stage under the parent deadline."""
        rem = self.remaining_seconds(now, reserve_cleanup=reserve_cleanup)
        if rem <= 0:
            elapsed = self.elapsed_seconds(now)
            raise SystemExit(
                f"Release 20-minute budget exceeded before stage '{stage}': "
                f"{elapsed:.1f}s elapsed (limit {self.total_budget_s}s, cleanup reserve {CLEANUP_RESERVE_SECONDS}s)."
            )
        stage_cap = STAGE_BUDGET_MAP.get(stage, self.total_budget_s)
        allowed = min(int(requested_sla), int(stage_cap), int(rem))
        if allowed <= 0:
            raise SystemExit(f"Release 20-minute budget exhausted for stage '{stage}' ({rem:.2f}s left).")
        return allowed

    def record_stage(self, stage: str, elapsed_s: float) -> None:
        self.stages[stage] = round(max(0.0, elapsed_s), 3)

    def decision(self, now: float | None = None) -> str:
        return "qualified_within_target" if self.elapsed_seconds(now) < self.total_budget_s else "complete_but_late"

    def summary(self, now: float | None = None) -> dict:
        elapsed = round(self.elapsed_seconds(now), 3)
        return {
            "total_budget_s": self.total_budget_s,
            "cleanup_reserve_s": CLEANUP_RESERVE_SECONDS,
            "elapsed_s": elapsed,
            "decision": self.decision(now),
            "milestones_s": dict(MILESTONE_TARGETS),
            "stage_budgets_s": dict(STAGE_BUDGET_MAP),
            "stage_elapsed_s": dict(self.stages),
        }
