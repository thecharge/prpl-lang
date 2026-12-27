"""Plan execution and audit stable release IDs against independently reviewed obligations."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time

FILES = ("release_graph.txt", "release_policy.txt", "release_checks.txt")
ROOT = Path(__file__).parent
ID = re.compile(r"(?:(?:run|dist)\.[a-z][a-z0-9_]*|check\.[a-z][a-z0-9_]*\.[a-z][a-z0-9_-]*)")
SCOPES = ("run", "dist", "check")


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def snapshot(root=ROOT):
    plan, policy, checks = [(root / name).read_text() for name in FILES]
    return dict(schema="release-graph-v1", plan=plan, policy=policy, checks=checks,
                graph_sha256=digest(plan), policy_sha256=digest(policy + "\0" + checks))


def parse(text, scopes, *, policy=False):
    result = {}
    for line in text.splitlines():
        if not line.strip():
            raise ValueError("Blank release obligation")
        name, *needs = line.split()
        if policy and name.startswith("dist.") and needs[-1:] == ["@isolated"]:
            needs.pop()
        if not ID.fullmatch(name) or name.split(".")[0] not in scopes:
            raise ValueError(f"Unknown release ID {name}")
        if name in result or len(needs) != len(set(needs)):
            raise ValueError(f"Duplicate release ID or dependency at {name}")
        result[name] = needs
    if not result:
        raise ValueError("Empty release policy or plan")
    return result


def group(items, scope):
    return {key: value for key, value in items.items() if key.startswith(scope + ".")}


def dependencies(items, scope):
    result = {}
    nodes = group(items, scope)
    if not nodes:
        raise ValueError(f"Missing {scope} plan")
    for name, needs in nodes.items():
        required = nodes.keys() - {name} if needs == ["*"] else set(needs)
        if not required <= nodes.keys():
            raise ValueError(f"Unknown prerequisite for {name}")
        result[name] = required
    return result


def resolve(edges):
    """Stable topological order, with the complete predecessor set for each job."""
    ordered = {}
    remaining = dict(edges)
    while remaining:
        name = next((key for key, needs in remaining.items() if needs <= ordered.keys()), None)
        if name is None:
            raise ValueError(f"Cyclic release prerequisites {list(remaining)}")
        needs = remaining.pop(name)
        ordered[name] = needs.union(*(ordered[other] for other in needs))
    return ordered


def owners(edges, stages):
    grouped = {stage: set() for stage in stages}
    for key in edges:
        owner = "dist." + key.split(".")[1]
        if owner not in grouped:
            raise ValueError(f"Unknown distribution owner for {key}")
        grouped[owner].add(key)
    for stage, names in grouped.items():
        previous = set().union(*(grouped[parent] for parent in stages[stage]))
        for name in names:
            if not edges[name] <= previous | names:
                raise ValueError(f"Undeclared owner dependency at {name}")
            edges[name].update(previous)


def validate(data):
    if data.get("schema") != "release-graph-v1" or data["graph_sha256"] != digest(data["plan"]):
        raise ValueError("Unknown or changed release graph")
    if data["policy_sha256"] != digest(data["policy"] + "\0" + data["checks"]):
        raise ValueError("Changed release policy")
    plan = parse(data["plan"], SCOPES)
    policy = parse(data["policy"], SCOPES, policy=True)
    checks = parse(data["checks"], ("check",))
    if any(checks.values()) or set(plan) != set(policy) | set(checks):
        raise ValueError("Release plan differs from independent coverage policy")
    graph = {}
    for scope in ("run", "dist"):
        graph[scope] = resolve(dependencies(plan, scope))
        for name, required in dependencies(policy, scope).items():
            if not required <= graph[scope][name]:
                raise ValueError(f"Missing required prerequisite for {name}")
    edges = dependencies(plan, "check")
    owners(edges, graph["dist"])
    graph["check"] = resolve(edges)
    for name, needs in group(policy, "check").items():
        if name not in checks or not set(needs) <= graph["check"][name]:
            raise ValueError(f"Missing required check prerequisite for {name}")
    return graph


def verify_order(edges, names):
    seen = set()
    for name in names:
        if name not in edges or name in seen:
            raise ValueError(f"Unexpected or duplicate obligation {name}")
        if not edges[name] <= seen:
            raise ValueError(f"Unfinished prerequisites for {name}")
        seen.add(name)
    if seen != edges.keys():
        raise ValueError(f"Missing obligations {sorted(edges.keys() - seen)}")


def isolated(data):
    """Only explicitly reviewed, independent gates without stage-cache writers may overlap."""
    jobs = {line.split()[0] for line in data["policy"].splitlines() if line.endswith(" @isolated")}
    owners = {"dist." + name.split(".")[1] for name in data["checks"].splitlines()}
    if jobs & owners:
        raise ValueError("A check writer cannot run in parallel")
    return jobs


def checked_batches(output, edges, permitted, slots):
    groups = [line.split() for line in output.splitlines()]
    verify_order(edges, [name for group in groups for name in group])
    for group in groups:
        if not group or len(group) > slots:
            raise ValueError("Invalid release concurrency")
        if len(group) > 1 and (not set(group) <= permitted or any(edges[key].intersection(group) for key in group)):
            raise ValueError("Unsafe release overlap")
    return groups


def batches(data, edges, slots):
    permitted = isolated(data)
    # Pass declaration order, not an already sorted schedule. PRPL chooses each ready job.
    jobs = [dict(name=name, needs=sorted(edges[name]), isolated=name in permitted)
            for name in parse(data["plan"], SCOPES) if name in edges]
    source = json.dumps(dict(jobs=jobs, slots=slots), separators=(",", ":"))
    cli = ROOT.parent / "target/debug/prpl"
    if not cli.is_file():
        raise ValueError("Run prpl-task preflight to build the PRPL planner host")
    result = subprocess.check_output([cli, "run", "--vm", "--level", "3", ROOT / "release_plan.prpl"],
                                     text=True, timeout=15, env=dict(os.environ, PRPL_PLAN_INPUT=source))
    return checked_batches(result, edges, permitted, slots)


def verify_checks(folder, graph, owner=None):
    rows = [json.loads(row) for row in (folder / "checks.jsonl").read_bytes().splitlines()]
    try:
        verify_order(graph["check"], [row.get("stage") for row in rows])
    except ValueError as error:
        raise ValueError(f"Invalid release checks: {error}") from error
    for row in rows:
        if owner and row.get("owner") != owner:
            raise ValueError("Mixed release checks from different invocations")
        if type(row.get("exit")) is not int or row["exit"] != 0:
            raise ValueError("Failed release checks")
        if type(row.get("elapsed_ns")) is not int or row["elapsed_ns"] < 0 or type(row.get("reused")) is not bool:
            raise ValueError("Invalid release checks metadata")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scope", choices=SCOPES)
    parser.add_argument("--folder", type=Path)
    parser.add_argument("--live", action="store_true")
    args = parser.parse_args()
    data = snapshot()
    graph = validate(data)
    if args.scope == "check":
        verify_checks(args.folder, graph)
        return
    edges = graph[args.scope]
    if args.scope == "dist" and args.folder:
        slots = 3 if len(os.sched_getaffinity(0)) >= 8 and shutil.disk_usage(args.folder).free >= 1024**3 else 1
    else:
        slots = 1
    if args.live:
        # Rehearse Pages before the tag preview. Publish actual assets before Pages.
        edges["run.pages"].add("run.publish")
    from release_stages import export_span
    started, tick = time.time_ns(), time.monotonic_ns()
    status = 1
    try:
        for group in batches(data, edges, slots):
            print(*group)
        status = 0
    finally:
        export_span("release.plan." + args.scope, started, time.monotonic_ns() - tick, status,
                    dict(jobs=len(edges), slots=slots, live=args.live))


if __name__ == "__main__":
    main()
