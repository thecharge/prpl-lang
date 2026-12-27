"""Compare two mutation runners on identical inputs without issuing qualification evidence."""

from collections import Counter
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

from mutation_packages import baseline, partition, reports
import mutation_plan as plan
import mutation_workload
from mutation_qualification import candidates, inventory
from release_base import previous_commit

REFERENCE = "a59fb6f8d91452963ba1fe532562ac2731504a15"
RUNTIME_REFERENCE = "7a3c075eb380d71ebae90c1e1bd6a978cead92cf"
SOURCES = ("crates/prpl-check/src/checker.rs", "crates/prpl-check/src/cluster.rs",
           "crates/prpl-check/src/lib.rs", "crates/prpl-cli/src/package_capabilities.rs")


def results(folder, expected):
    plan.checked_report(folder)
    rows = json.loads((folder / "outcomes.json").read_bytes())["outcomes"]
    tests = baseline((folder / "log/baseline.log").read_text())
    outcomes = Counter((row["scenario"]["Mutant"]["name"], row["summary"]) for row in rows[1:])
    if Counter(name for name, _ in outcomes.elements()) != expected:
        raise ValueError("Different mutation inventory")
    times = Counter()
    for row in rows[1:]:
        for phase in row["phase_results"]:
            times[phase["phase"]] += phase["duration"]
    return (tests, outcomes), dict(worker_seconds=times, baseline_tests=tests.total(), mutations=expected.total())


def measure(folder, driver, diff, expected):
    folder.mkdir()
    with tempfile.TemporaryDirectory(dir=folder) as work:
        (Path(work) / "changes.diff").write_bytes(diff)
        start = time.monotonic()
        subprocess.run(["bash", driver, work, folder], cwd=plan.ROOT, check=True,
                       env=dict(os.environ, CARGO_MUTANTS_JOBS="4"))
        seconds = time.monotonic() - start
    identities, metrics = results(folder / "mutants.out", expected)
    return identities, dict(metrics, elapsed_seconds=seconds)


def benchmark_scope(revision, history, runtime, release_base):
    if runtime:
        diff = plan.git("diff", "--no-renames", "--no-ext-diff", release_base, revision,
                        "--", "crates/prpl-diag/src/runtime.rs")
        return diff, RUNTIME_REFERENCE
    if history:
        changed = plan.git("diff", "-U0", "--no-renames", "--no-ext-diff", release_base, revision, "--", "crates")
        diff, slow = mutation_workload.workload(history, changed)
        if not slow <= inventory(diff).keys():
            raise ValueError("Missing outliers in selected benchmark")
        return diff, mutation_workload.REFERENCE
    return plan.git("diff", "--no-renames", "--no-ext-diff", release_base, revision, "--", *SOURCES), REFERENCE


def grouped(folder, diff, expected):
    folder.mkdir()
    rows = candidates(diff)
    groups = partition(rows, 4, len(os.sched_getaffinity(0)))
    start = time.monotonic()
    plan.run_scope(diff, folder, start, groups)
    names, _ = reports(folder, groups, plan.checked_report, plan.digest)
    if names != expected:
        raise ValueError("Different worker inventory")
    tests, outcomes = Counter(), Counter()
    for index, group in enumerate(groups):
        scope = Counter(row["name"] for row in rows if row["package"] in group)
        (passed, classified), _ = results(folder / f"worker-{index}/mutants.out", scope)
        tests.update(passed)
        outcomes.update(classified)
    return (tests, outcomes), dict(elapsed_seconds=time.monotonic() - start, groups=groups,
                                   baseline_tests=tests.total(), mutations=names.total())


def reference_run(output, base, args, diff, expected):
    with tempfile.TemporaryDirectory() as temp:
        original = Path(temp) / plan.DRIVER.name
        original.write_bytes(plan.git("show", f"{base}:scripts/{original.name}"))
        policies = [plan.WORKER_POLICY, plan.TEST_POLICY] if args.outliers or args.runtime or args.packages else []
        if args.runtime or args.packages:
            policies.extend([plan.SCHEDULER, plan.HISTORY])
        for policy in policies:
            path = Path(temp) / policy.name
            path.write_bytes(plan.git("show", f"{base}:scripts/{policy.name}"))
            if policy == plan.SCHEDULER:
                path.chmod(0o700)
        return measure(output / "before", original, diff, expected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--outliers", type=Path, help="Prior mutants.out with recorded slow cases")
    group.add_argument("--runtime", action="store_true", help="Compare runtime diagnostic mutations")
    group.add_argument("--packages", action="store_true", help="Compare shared queue and package workers")
    args = parser.parse_args()
    release_base = previous_commit()
    revision = plan.git("rev-parse", "HEAD").decode().strip()
    if args.packages:
        files = ("prpl-check/src/cluster.rs", "prpl-diag/src/checking.rs",
                 "prpl-config/src/starter.rs", "prpl-backend-smt/src/solver.rs")
        diff = plan.git("diff", "--no-renames", "--no-ext-diff", release_base, revision,
                        "--", *("crates/" + name for name in files))
        base = revision
    else:
        diff, base = benchmark_scope(revision, args.outliers, args.runtime, release_base)
    if plan.git("status", "--porcelain") or plan.git("diff", base, revision, "--", "crates", ".cargo"):
        raise ValueError("Expected clean sources and mutation policy matching the reference")
    root = plan.ROOT / "target/delivery"
    root.mkdir(parents=True, exist_ok=True)
    output = Path(tempfile.mkdtemp(prefix="mutation-speed-", dir=root))
    print(output, flush=True)
    full = inventory(plan.git("diff", "--no-renames", "--no-ext-diff", release_base, revision, "--", "crates"))
    expected = inventory(diff)
    reference = inventory(plan.git("diff", "--no-renames", "--no-ext-diff", release_base, base, "--", "crates"))
    if full != reference or not expected <= full:
        raise ValueError("Release inventory changed")
    old, before = reference_run(output, base, args, diff, expected)
    if args.packages:
        new, after = grouped(output / "after", diff, expected)
    else:
        new, after = measure(output / "after", plan.DRIVER, diff, expected)
    if old != new or plan.git("status", "--porcelain") or plan.git("rev-parse", "HEAD").decode().strip() != revision:
        raise ValueError("Tests, outcomes or candidate changed")
    improvement = 1 - after["elapsed_seconds"] / before["elapsed_seconds"]
    summary = dict(commit=revision, reference=base, release_inventory=full.total(),
                   before=before, after=after, improvement=improvement)
    (output / "comparison.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary))
    if improvement <= 0:
        raise SystemExit("No measured speedup")


if __name__ == "__main__":
    main()
