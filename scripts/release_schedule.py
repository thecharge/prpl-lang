"""Schedule only the work selected by the SQLite release planner."""

from __future__ import annotations

import os
import re

import release_budget

EVIDENCE_PRODUCER_GATES = frozenset({
    "gate-rust",
    "gate-coverage",
    "gate-mutations",
    "gate-perf",
})
GATE_EXECUTION_WAVES: tuple[tuple[tuple[str, ...], bool], ...] = (
    (
        (
            "gate-standards",
            "gate-security",
            "gate-formal",
            "gate-docs-site",
            "gate-wasm-browser",
            "gate-agent-skills",
        ),
        True,
    ),
    (("gate-coverage", "gate-mutations"), True),
    (
        (
            "gate-rust",
            "gate-runtime-c11",
            "gate-conformance-examples",
            "gate-embedded-gpu-cluster",
        ),
        True,
    ),
    (("gate-perf",), False),
)


def apply_cold_mode(plan: dict) -> dict:
    updated = dict(plan)
    gate_plans = []
    all_tasks = []
    for gate in plan.get("gate_plans", []):
        entry = dict(gate)
        entry["status"] = "forced_cold"
        entry["cache_bypass"] = True
        gate_plans.append(entry)
        all_tasks.append(entry["task"])
    updated["cold"] = True
    updated["gate_plans"] = gate_plans
    updated["cached_tasks"] = []
    updated["dirty_tasks"] = all_tasks
    updated["requires_package_rebuild"] = True
    updated["ready_to_release"] = False
    return updated


def partition_dirty_waves(dirty_tasks: list[str]) -> list[tuple[list[str], bool]]:
    """Group dirty gates into Taskfile-aligned parallel waves with exclusive gate-perf."""
    pending = [t for t in dirty_tasks if t != "package"]
    pending_set = set(pending)
    waves: list[tuple[list[str], bool]] = []
    assigned: set[str] = set()
    for wave_tasks, parallel in GATE_EXECUTION_WAVES:
        selected = [t for t in wave_tasks if t in pending_set]
        if selected:
            waves.append((selected, parallel and len(selected) > 1))
            assigned.update(selected)
    extras = [t for t in pending if t not in assigned]
    if extras:
        waves.insert(max(0, len(waves) - (1 if waves and waves[-1][0] == ["gate-perf"] else 0)), (extras, False))
    return waves


def validate_plan(plan, returncode, mandatory):
    """The CLI returns 1 for a valid plan waiting for evidence producers."""
    if not isinstance(plan, dict) or type(plan.get("gates_passed")) is not bool:
        raise SystemExit("Malformed hypergraph release plan")
    if returncode != int(not plan["gates_passed"]):
        raise SystemExit(f"Unexpected graph release-plan exit {returncode}")
    if plan.get("authorization") not in {"pending", "authorized", "blocked"}:
        raise SystemExit("Missing or invalid hypergraph authorization")
    counts = [plan.get(k) for k in ("gate_violations", "structural_gate_violations", "missing_evidence_violations")]
    if any(type(n) is not int or n < 0 for n in counts) or counts[0] != sum(counts[1:]):
        raise SystemExit("Invalid hypergraph violation counts")
    if plan["gates_passed"] != (counts[0] == 0):
        raise SystemExit("Inconsistent hypergraph verdict")
    _validate_inventory(plan, mandatory)


def _validate_inventory(plan, mandatory):
    dirty, cached = plan.get("dirty_tasks", []), plan.get("cached_tasks", [])
    expected = mandatory | {"package"}
    if set(dirty + cached) != expected or len(dirty + cached) != len(expected):
        raise SystemExit("Incomplete or duplicate hypergraph task inventory")
    entries = plan.get("gate_plans", [])
    if len(entries) != len(expected) or {e["task"] for e in entries} != expected:
        raise SystemExit("Incomplete hypergraph task details")
    for entry in entries:
        status = "cached" if entry["task"] in cached else "dirty"
        if entry.get("status") != status:
            raise SystemExit(f"Inconsistent gate plan for {entry['task']}")
        if status == "cached" and not re.fullmatch("[0-9a-f]{64}", entry.get("closure_digest", "")):
            raise SystemExit(f"Invalid cached closure for {entry['task']}")
    if "package" in dirty and not plan.get("requires_package_rebuild"):
        raise SystemExit("Dirty package requires rebuild")


def check_blockers(plan):
    hard = plan.get("structural_gate_violations", plan.get("hard_violations"))
    if plan.get("authorization") == "blocked" or hard or plan.get("hard_violations"):
        raise SystemExit("Hypergraph gates failed structural checks or blocked authorization")
    if plan["gates_passed"]:
        return
    total = plan["gate_violations"]
    renewable = plan.get("missing_evidence_violations", total if "hard_violations" in plan else None)
    if hard != 0 or not total or renewable != total or not EVIDENCE_PRODUCER_GATES.intersection(plan["dirty_tasks"]):
        raise SystemExit(f"Hypergraph gates failed with {total} violation(s) without sufficient producers")


def _dispatch(run, task_bin, wave, sla, cold, budget, stage, *, force=False):
    with release_budget.stage(budget, stage):
        seconds = budget.effective_stage_sla(stage, sla) if budget else sla
        flags = ["-f"] if cold or force else []
        if len(wave) > 1:
            flags.append("-p")
        env = dict(os.environ, PRPL_NO_CACHE="1") if cold else None
        run([task_bin, *flags, "-t", "Taskfile.yml", *wave, "--sla", str(seconds)], env=env)


def execute(run, task_bin, plan, args, cold, budget):
    """Stop failed source mutations before either independent package build."""
    dirty = list(plan["dirty_tasks"])
    cached = plan.get("cached_tasks", [])
    tests = "mutations_and_tests"
    if cached and not cold:
        # The planner checks input closures. The runner also recomputes commands and environment.
        with release_budget.stage(budget, tests):
            status = run([task_bin, "--status", "-t", "Taskfile.yml", *cached], check=False)
            if status.returncode:
                # Re-enter the normal cache-aware runner. Unchanged tasks can still hit individually.
                dirty.extend(cached)
    if "gate-mutations" in dirty:
        _dispatch(run, task_bin, ["gate-mutations"], args.sla, cold, budget, tests)
        dirty.remove("gate-mutations")
    with release_budget.stage(budget, tests):
        run(["python3", "-B", "scripts/check_mutation_evidence.py"])
    if cold or args.force_package or plan["requires_package_rebuild"] or "package" in dirty:
        _dispatch(run, task_bin, ["package"], args.sla, cold, budget, "package_and_rehearsal",
                  force=args.force_package)
    run_waves(run, task_bin, dirty, args.sla, cold, budget)


def run_waves(run, task_bin, dirty, sla, cold, budget):
    for wave, parallel in partition_dirty_waves(dirty):
        stage = "perf_policy_seal" if wave == ["gate-perf"] else "mutations_and_tests"
        for group in [wave] if parallel else [[task] for task in wave]:
            _dispatch(run, task_bin, group, sla, cold, budget, stage)
