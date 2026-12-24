"""Render proof inputs and runtime loop bounds from the checked sources."""

import argparse
from pathlib import Path
import re
import shlex

ROOT = Path(__file__).resolve().parents[1]
GUIDE = ROOT / "docs/dev/formal-checks.md"
PROPERTIES = {
    "owner": "Pointer fields, owner records, and clearing secrets",
    "tree": "Allocation errors and region cleanup",
    "slab": "Slot sizes, lookup results, and memory use",
    "mem": "Memory limits, ring order, and board snapshots",
    "embedded_slab": "Four slots, hole reuse, scratch rewind, full arena and reset",
    "embedded_irq": "Interrupt queue overflow, cancellation, stale tokens and replacement",
    "embedded_dma": "Buffer handoff, cancellation, failed cache maintenance and stale tokens",
}


def formulas(directory):
    rows = ["| Formula | Logic | Required result |", "| --- | --- | --- |"]
    for path in sorted(directory.rglob("*.smt2")):
        text = path.read_text()
        logic, = re.findall(r"^\(set-logic (\w+)\)", text, re.MULTILINE)
        verdict = "sat" if path.name.startswith("neg_") else "unsat"
        if directory.name == "smt-alethe" and f"; expect: {verdict}" not in text.splitlines():
            raise ValueError(f"Incorrect expectation in {path}")
        rows.append(f"| `{path.relative_to(directory)}` | `{logic}` | `{verdict}` |")
    if len(rows) == 2:
        raise ValueError(f"Missing formulas in {directory}")
    return "\n".join(rows)


def rewrites(directory):
    rows = []
    for path in sorted(directory.glob("*.opt")):
        names = re.findall(r"^Name: (\w+)$", path.read_text(), re.MULTILINE)
        if not names or len(set(names)) != len(names):
            raise ValueError(f"Missing or duplicate rewrite in {path}")
        rows.extend(f"- `{path.name}` checks `{name}`." for name in names)
    if not rows:
        raise ValueError("Missing rewrite models")
    return "\n".join(rows)


def runtime_bounds(script):
    rows = ["| Harness | Loop limit | Properties |", "| --- | --- | --- |"]
    found = set()
    for line in script.splitlines():
        if not line.strip().startswith("cbmc "):
            continue
        args = shlex.split(line)
        name, = re.findall(r"/harness_(\w+)\.c\b", line)
        bound = int(args[args.index("--unwind") + 1])
        if name in found or bound <= 0:
            raise ValueError(f"Invalid harness or limit for {name}")
        found.add(name)
        override = args[args.index("--unwindset") + 1] if "--unwindset" in args else ""
        limit = f"{bound} with `{override}`" if override else str(bound)
        rows.append(f"| `harness_{name}.c` | {limit} | {PROPERTIES[name]} |")
    if found != PROPERTIES.keys() or "--unwinding-assertions" not in script:
        raise ValueError("Incomplete runtime proof inventory")
    return "\n".join(rows)


def render(root):
    formal = root / "formal"
    return (formal / "verification.md.in").read_text().format(
        language=formulas(formal / "smt-alethe"),
        ir=formulas(formal / "ir-val"),
        rewrites=rewrites(formal / "ir-val"),
        runtime=runtime_bounds((root / "scripts/verify_runtime_c11.sh").read_text()),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    page = render(ROOT)
    if args.write:
        GUIDE.write_text(page)
    elif GUIDE.read_text() != page:
        raise SystemExit("Formal check reference differs from the proof inputs.")
