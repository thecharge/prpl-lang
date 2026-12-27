"""Use prior Cargo replay timings to order tests, never to qualify a replacement."""

from contextlib import closing
from copy import deepcopy
import re
from types import SimpleNamespace

import hypergraph_db as graph
from mutation_build import selected_packages
import mutation_bundle_replay as replay
from mutation_bundle_controls import validate_entry
from release_receipts import fingerprint

SURFACE = "run:cargo_replay"


def package_keys(conn, rows, closures):
    """Share the memo only within one immutable candidate campaign."""
    memo = {} if closures is None else closures
    for package in sorted(selected_packages(rows)):
        if package not in memo:
            memo[package] = graph.crate_closure_digest(conn, package, graph.ROOT)
    return memo


def observation(edge, keys):
    surface, crate, status, row, closure, target, test, samples, nanos = edge
    if surface != SURFACE or status != "status:ok" or samples != 1 or nanos <= 0:
        return None
    if not (match := re.fullmatch(r"target:([\w-]+)/([\w-]+)/([\w-]+)", target)):
        return None
    if not re.fullmatch(r"test:[\w:]+", test):
        return None
    package, kind, name = match.groups()
    if crate != f"crate:{package}" or package not in keys or closure != f"closure:{keys[package]}":
        return None
    binary = SimpleNamespace(package=package, kind=kind, name=name)
    return (package, row), (nanos, replay.cargo_name(binary), test.removeprefix("test:"))


def learn(rows, history, *, closures=None):
    """Return scheduling hints only. A changed row or crate closure gets no graph hint."""
    result = deepcopy(history)
    best = {}
    with closing(graph.connect(graph.DEFAULT_DB)) as conn:
        keys = package_keys(conn, rows, closures)
        for edge in graph.query_by_node(conn, SURFACE, range(7)):
            if candidate := observation(edge, keys):
                key, value = candidate
                best[key] = min(value, best.get(key, value))
    for row in rows:
        key = "row:" + fingerprint(row)
        if hint := best.get((row["package"], key)):
            result[key] = hint[1:]
    return result


def append_result(conn, row, result, closure):
    package = row["package"]
    target, test = result["target"], result["test"]
    validate_entry(dict(target=target, sha256=result["sha256"], tests=[test]))
    if result["name"] != row["name"] or target.split("/")[0] != package:
        raise ValueError("Cargo replay observation differs from its replacement")
    replay.check_trials(result)
    nanos = round(replay.duration(result) * 1_000_000_000)
    if nanos <= 0:
        raise ValueError("Missing Cargo replay timing")
    graph.add_hyperedge(conn, [SURFACE, f"crate:{package}", "status:ok", "row:" + fingerprint(row),
                              f"closure:{closure}", f"target:{target}", f"test:{test}"],
                        samples=1, total_ns=nanos)


def record(rows, detected, *, closures=None):
    """Append one batch of confirmed timings atomically, excluding compiler rejections."""
    seen = set()
    with closing(graph.connect(graph.DEFAULT_DB)) as conn, conn:
        keys = package_keys(conn, rows, closures)
        conn.execute("BEGIN IMMEDIATE")
        for result in detected:
            number = result["id"]
            if type(number) is not int or not 1 <= number <= len(rows) or number in seen:
                raise ValueError("Unknown or repeated Cargo observation")
            row = rows[number - 1]
            append_result(conn, row, result, keys[row["package"]])
            seen.add(number)
    return len(seen)
