#!/usr/bin/env python3
"""Twenty-minute (1,200 s) end-to-end release budget clock and stage accounting.

Tracks a single monotonic parent deadline across the stages the driver executes.
Allocations for external steps do not count as evidence that those steps ran.
"""

from __future__ import annotations

import os
import signal
import subprocess
import time
from contextlib import contextmanager, nullcontext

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
        self.active: tuple[str, float] | None = None

    def allowance(self, stage: str, now: float, reserve_cleanup: bool = True) -> float:
        spent = self.stages.get(stage, 0.0)
        if self.active and self.active[0] == stage:
            spent += max(0.0, now - self.active[1])
        remaining = self.remaining_seconds(now, reserve_cleanup=reserve_cleanup)
        return min(remaining, STAGE_BUDGET_MAP[stage] - spent)

    def timeout(self) -> float:
        if self.active is None:
            remaining = self.remaining_seconds()
            name = "release"
        else:
            name, _ = self.active
            remaining = self.allowance(name, time.monotonic(), name != "final_cleanup")
        if remaining <= 0:
            raise SystemExit(f"Release budget exhausted during {name}")
        return remaining

    @contextmanager
    def stage(self, name: str):
        if self.active:
            raise RuntimeError(f"Overlapping release stages: {self.active[0]} and {name}")
        start = time.monotonic()
        self.active = (name, start)
        try:
            self.timeout()
            yield
            self.timeout()
        finally:
            self.active = None
            self.record_stage(name, time.monotonic() - start)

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
        now = time.monotonic() if now is None else now
        rem = self.remaining_seconds(now, reserve_cleanup=reserve_cleanup)
        if rem <= 0:
            elapsed = self.elapsed_seconds(now)
            raise SystemExit(
                f"Release 20-minute budget exceeded before stage '{stage}': "
                f"{elapsed:.1f}s elapsed (limit {self.total_budget_s}s, cleanup reserve {CLEANUP_RESERVE_SECONDS}s)."
            )
        stage_cap = self.allowance(stage, now, reserve_cleanup)
        allowed = min(int(requested_sla), int(stage_cap), int(rem))
        if allowed <= 0:
            raise SystemExit(f"Release 20-minute budget exhausted for stage '{stage}' ({rem:.2f}s left).")
        return allowed

    def record_stage(self, stage: str, elapsed_s: float) -> None:
        self.stages[stage] = self.stages.get(stage, 0.0) + max(0.0, elapsed_s)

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
            "stage_elapsed_s": {k: round(v, 3) for k, v in self.stages.items()},
        }


def stage(budget: ReleaseBudgetTracker | None, name: str):
    return budget.stage(name) if budget else nullcontext()


def run_bounded(budget: ReleaseBudgetTracker | None, cmd: list[str], **kwargs):
    """Give each owned child the remainder of its stage, including process startup."""
    if budget is None:
        return subprocess.run(cmd, **kwargs)
    budget.timeout()
    check = kwargs.pop("check", False)
    if kwargs.pop("capture_output", False):
        kwargs.update(stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    with subprocess.Popen(cmd, start_new_session=os.name == "posix", **kwargs) as proc:
        try:
            out, err = proc.communicate(timeout=budget.timeout())
        except BaseException as exc:
            # Only this invocation's new session is ours to terminate.
            if os.name == "posix":
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            else:
                proc.kill()
            proc.wait()
            if isinstance(exc, subprocess.TimeoutExpired):
                raise SystemExit(f"Release budget expired running {cmd[0]}") from exc
            raise
        budget.timeout()
        result = subprocess.CompletedProcess(cmd, proc.returncode, out, err)
        if check:
            result.check_returncode()
        return result
