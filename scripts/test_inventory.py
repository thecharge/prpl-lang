"""Independent declaration ledger and engine result checks for R1."""
from collections import defaultdict
import csv
from dataclasses import dataclass
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
LEDGER = ROOT / "tests/language/test_inventory.csv"
# Skip comments and quoted literals before looking for a declaration. A tier
# decorator can be on the same line. The list is independent of CLI discovery.
TOKEN = re.compile(r"//[^\n]*|`(?:\\[\s\S]|[^`\\])*`|\btest\s+`((?:\\[\s\S]|[^`\\])*)`")


def test_names(source):
    return [match[1] for match in TOKEN.finditer(source) if match[1] is not None]
# Inline tests in a package are linked by its entry. The book has package-wide
# coverage requirements, so the complete package must run as one command.
ENTRIES = {
    "examples/vector_db/kernel": "batch.prpl",
    "examples/vector_db/server": "mini_qdrant_server.prpl",
    "tests/language/book": ".",
}


@dataclass(frozen=True)
class Case:
    source: str
    template: str
    name: str
    tier: str
    runs: int
    expected: str


def catalog(path=LEDGER):
    with path.open(encoding="utf-8", newline="") as stream:
        rows = csv.reader(stream, strict=True)
        require(next(rows, None) == ["source", "template", "case", "tier", "runs", "expected"],
                "missing or invalid test inventory header")
        return [Case(source, template, name, tier, int(runs), expected)
                for source, template, name, tier, runs, expected in rows]


def discover(root=ROOT):
    tracked = subprocess.check_output(
        ["git", "ls-files", "-co", "--exclude-standard", "-z", "--", "*.prpl"], cwd=root)
    found = {}
    mirrors = {}
    for raw in sorted(set(tracked.split(b"\0")) - {b""}):
        name = raw.decode("utf-8")
        if name.startswith("assets/prpl/"):
            continue
        path = root / name
        if not path.is_file():
            continue
        source = path.read_text(encoding="utf-8")
        declarations = test_names(source)
        if not declarations:
            continue
        if name.startswith("site/examples/"):
            mirrors[name.removeprefix("site/")] = path
            continue
        found[name] = declarations
    for name in set(mirrors) | {p for p in found if p.startswith("examples/")}:
        if name not in mirrors or name not in found or mirrors[name].read_bytes() != (root / name).read_bytes():
            raise ValueError(f"{name}: published example and executable source differ")
    return found


def validate_inventory(cases, declarations):
    recorded = defaultdict(list)
    unique = set()
    for case in cases:
        key = case.source, case.name
        require(case.tier in {"Unit", "Integration", "E2e"} and case.name and case.template,
                f"invalid case identity {key}")
        if key in unique or case.expected not in {"pass", "F001", "F007", "E042", "E043", "drift"}:
            raise ValueError(f"duplicate or invalid expectation {key}")
        unique.add(key)
        if case.runs not in ({0} if case.expected.startswith("E") else {1, 100}):
            raise ValueError(f"invalid trial count for {key}")
        if case.template not in recorded[case.source]:
            recorded[case.source].append(case.template)
    if not cases or recorded != declarations:
        changed = [p for p in recorded.keys() | declarations.keys() if recorded.get(p) != declarations.get(p)]
        raise ValueError(f"test declaration inventory changed: {sorted(changed)}")


def grouped(cases):
    suites = defaultdict(list)
    for case in cases:
        path = Path(case.source)
        suites[(str(path.parent), ENTRIES.get(str(path.parent), path.name))].append(case)
    return suites


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def check_case(observed, expected):
    label = expected.name
    require(observed["name"] == label and observed["tier"] == expected.tier, f"{label}: wrong name or tier")
    require(type(observed["runs"]) is int and observed["runs"] == expected.runs, f"{label}: wrong trial count")
    wanted = None if expected.expected in {"pass", "drift"} else expected.expected
    require(observed["fault_code"] == wanted and observed["passed"] is (wanted is None),
            f"{label}: expected {expected.expected}, got {str(observed.get('error'))[:300]}")
    require(bool(observed["error"]) == bool(wanted), f"{label}: inconsistent failure result")
    require(isinstance(observed["stdout"], str) and isinstance(observed["stderr"], str),
            f"{label}: missing output stream")
    if wanted:
        require(type(observed["fault_line"]) is int and observed["fault_line"] > 0,
                f"{label}: missing fault line")
    else:
        require(observed["fault_line"] is None and observed["error"] is None,
                f"{label}: fault on a passing case")


def validate_coverage(cases, report):
    coverage = report["coverage"]
    hit, total = coverage["covered_lines"], coverage["total_lines"]
    empty = 0 if cases[0].expected in {"drift", "E042"} else 100
    require(type(hit) is int and type(total) is int and 0 <= hit <= total and
            coverage["percent"] == (100 * hit // total if total else empty)
            and isinstance(coverage["missed_by_file"], dict), "invalid coverage")


def validate_executions(engine, cases, report):
    count = sum(case.runs for case in cases)
    witnesses = {engine: {"tree": count, "slab": count}} if count else {}
    require(report["executions"] == witnesses and
            all(type(n) is int for n in report["executions"].get(engine, {}).values()), f"expected {witnesses}, got {report['executions']}")


def validate_drift(cases, status, report):
    require(status == 2 and not report["cases"] and len(report["drift"]) == 1, "missed backend drift")
    pair = report["drift"][0]
    require(len(cases) == 1 and len(pair) == 2, "wrong backend drift counts")
    for actual, backend in zip(pair, ("tree", "slab")):
        check_case(actual, cases[0])
        require(actual["stdout"] == backend + "\n", "drift is not caused by backend selection")


def check_unexpected_drift(engine, cases, report):
    # A runner stops before computing coverage on backend drift. Report the first
    # divergent trial without printing its payloads, even when counts are partial.
    if report["drift"] and cases[0].expected != "drift":
        pair = report["drift"][0]
        require(isinstance(pair, list) and len(pair) == 2 and
                all(isinstance(row, dict) for row in pair), "invalid drift report")
        tree, slab = pair
        fields = sorted(k for k in tree.keys() | slab.keys() if tree.get(k) != slab.get(k))
        codes = [row["fault_code"] or "none" for row in pair]
        raise ValueError(f"{engine} {tree['name']} trial {tree['runs']}: "
                         f"tree/slab differ on {fields} (faults {codes})")


def validate_report(engine, cases, status, report):
    require(cases and report["filter"] is None and not report["diagnostics"], "empty or filtered test suite")
    check_unexpected_drift(engine, cases, report)
    validate_coverage(cases, report)
    expected = {case.name: case for case in cases}
    require(len(expected) == len(cases), "duplicate test names in package")
    validate_executions(engine, cases, report)
    if cases[0].expected == "drift":
        validate_drift(cases, status, report)
        return
    require(status == int(any(c.expected != "pass" for c in cases)), f"unexpected exit {status}")
    require(not report["drift"], "unexpected memory backend divergence")
    actual = report["cases"]
    require(len(actual) == len(cases) and {r["name"] for r in actual} == expected.keys(),
            f"missing or extra tests: {sorted({r['name'] for r in actual} ^ expected.keys())}")
    for row in actual:
        check_case(row, expected[row["name"]])


def compare(vm, native):
    if vm == native:
        return
    for left, right in zip(vm.get("cases", []), native.get("cases", [])):
        if left != right:
            fields = sorted(k for k in left.keys() | right.keys() if left.get(k) != right.get(k))
            raise ValueError(f"{left['name']}: VM and C11 differ on {fields}")
    raise ValueError("VM and C11 differ in coverage, drift or diagnostics")
