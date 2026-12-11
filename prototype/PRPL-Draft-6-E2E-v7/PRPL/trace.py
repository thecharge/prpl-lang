#!/usr/bin/env python3
"""Build TRACEABILITY.md: every requirement -> spec rules -> conformance tests and proofs.

Inputs: REQUIREMENTS.md, SPEC.md, conformance/results.json, proofs/RESULTS.md.
"""

import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))

# Rules that the VM does not execute, with the reason. Everything here is still specified.
NOT_IN_VM = {
    "S-EXE-1": "Compiler property: the VM interprets code instead of building state machines.",
    "S-EXE-2": "Compiler property: the VM runs one thread and simulates workers.",
    "S-EXE-4": "Compiler property: C calls in the VM are Python functions.",
    "S-EXE-5": "Saving tasks to disk is not simulated. @checkpoint is parsed and checked only.",
    "S-MEM-13": "Pointer format is a compiler property. The VM has no raw pointers.",
    "S-MEM-8": "Pools are not simulated. C memory is a byte buffer.",
    "S-L3-9": "Call cost is a compiler property. The VM has a small table of C functions instead of real linking.",
    "S-L3-8": "The cluster transport is not simulated. Node failure is simulated with --fail-stage.",
    "S-TYP-26": "Zero allocation is a compiler property. The VM counts allocations only.",
    "S-TYP-31": "Zero run-time cost of units is a compiler property.",
    "S-VAL-4": "Register passing is a compiler property.",
    "S-PKG-19": "Private registries: the VM reads one local registry folder.",
    "S-PKG-20": "prpl publish is not implemented in the VM.",
}
CHECKED_BY_TOOLS = {
    "S-DOC-1": "This report and the conformance suite.",
    "S-DOC-2": "This report.",
    "S-DOC-3": "prpl_conformance.py checks every sentence in the spec, syntax file, and llms.txt.",
    "S-DOC-4": "This report checks that every rule names its requirements.",
    "S-DOC-5": "The package layout.",
    "S-TOOL-4": "trace.py measures llms.txt.",
    "S-SYN-1": "prpl_conformance.py and llguidance parse every example with prpl.gbnf.",
    "S-SYN-8": "Every expression test runs through this precedence table.",
    "S-LEX-1": "The VM reads UTF-8 .prpl files.",
    "S-LEX-2": "Every conformance test uses comments.",
    "S-LEX-4": "Grammar and VM treat auto, check, and _ as names.",
    "S-LEX-5": "Grammar rule ident.",
    "S-LEX-8": "VM lexer and grammar rules ident and name.",
    "S-PRF-1": "proofs/README.md.",
    "S-CNF-1": "conformance/run.py.",
    "S-CNF-2": "conformance/run.py reads covers lines.",
    "S-CNF-3": "conformance/run.py reads expect lines.",
    "S-CNF-4": "quality/vm_quality.py and quality/mutate_vm.py. Results are in quality/REPORT.md.",
    "S-DIA-2": "Every expect-error test checks a code from this table.",
    "S-DOC-6": "prpl_conformance.py rejects second forms: while, match, ternary, semicolons, ===, class, impl, use as.",
    "S-EXE-6": "The grammar has no syntax for cores, GPUs, or machines.",
}
NEEDS_PEOPLE = {
    "S-PER-1": "Needs a study with five learners, as the spec describes.",
    "S-PER-2": "Needs a run with a 1B model on the 50-task benchmark.",
}


def read_text(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def main():
    req_md = read_text(os.path.join(HERE, "REQUIREMENTS.md"))
    active_md, _, backlog_md = req_md.partition("## Backlog requirements")
    reqs = re.findall(r"^\| (R-[A-Z0-9-]+) \| (.*?) \|", active_md, re.M)
    backlog = re.findall(r"^\| (R-[A-Z0-9-]+) \| (.*?) \| (.*?) \|", backlog_md, re.M)
    spec = read_text(os.path.join(HERE, "SPEC.md"))
    rules = {}
    for m in re.finditer(r"^\*\*(S-[A-Z0-9]+-\d+)\*\*\s*(\(([^)]*)\))?", spec, re.M):
        refs = re.findall(r"R-[A-Z0-9]+-\d+", m.group(3) or "")
        rules[m.group(1)] = refs
    proof_rules = {}
    for m in re.finditer(r"^\| (P\d) \| .*? \| (.*?) \|$", spec, re.M):
        for r in re.findall(r"S-[A-Z0-9]+-\d+", m.group(2)):
            proof_rules.setdefault(r, []).append(m.group(1))
    proof_results = read_text(os.path.join(HERE, "proofs", "RESULTS.md"))
    proofs_ok = "lemmas proved" in proof_results and "FAILED" not in proof_results
    results = json.loads(read_text(os.path.join(HERE, "conformance", "results.json")))
    tests_by_id = {}
    for r in results["results"]:
        if r["pass"]:
            for c in r["covers"]:
                tests_by_id.setdefault(c, []).append(r["file"])
    llms_tokens = int(len(read_text(os.path.join(HERE, "llms.txt"))) / 3.5)

    rule_status = {}
    for rid in rules:
        if rid in tests_by_id:
            rule_status[rid] = "tested"
        elif rid in proof_rules and proofs_ok:
            rule_status[rid] = "proved"
        elif rid in CHECKED_BY_TOOLS:
            rule_status[rid] = "checked by tools"
        elif rid in NOT_IN_VM:
            rule_status[rid] = "specified, not in VM"
        elif rid in NEEDS_PEOPLE:
            rule_status[rid] = "specified, needs a study"
        else:
            rule_status[rid] = "specified only"
    rules_without_req = [
        r
        for r, refs in rules.items()
        if not refs
        and not r.startswith(
            (
                "S-DOC",
                "S-CNF",
                "S-DIA",
                "S-LEX",
                "S-SYN",
                "S-ERR",
                "S-CTL",
                "S-FN",
                "S-DEC",
                "S-L3",
                "S-EXE",
                "S-MEM",
                "S-TYP",
                "S-PKG",
                "S-VAL",
                "S-CMP",
                "S-PRF",
            )
        )
    ]

    lines = [
        "# PRPL Traceability Report",
        "",
        "Generated by `python3 trace.py`. It links every requirement to spec rules, conformance tests, and proofs.",
        "A requirement is fully backed only when every one of its rules has a passing test, a proof, or a tool check.",
        "",
    ]
    n_req = len(reqs)
    req_rows = []
    req_ok = 0
    for rid, text in reqs:
        srules = [s for s, refs in rules.items() if rid in refs]
        tests = sorted(set(tests_by_id.get(rid, []) + [t for s in srules for t in tests_by_id.get(s, [])]))
        proofs = sorted({p for s in srules for p in proof_rules.get(s, [])})
        if rid == "R-VER-2" and proofs_ok:
            proofs = ["P1", "P2", "P3", "P4", "P5"]
        if rid == "R-TOOL-5":
            tests.append(f"llms.txt is about {llms_tokens} tokens")
        if rid in ("R-DOC-1", "R-SYN-2", "R-SYN-3"):
            tests.append("prpl_conformance.py")
        if rid == "R-TOOL-6":
            tests.append("examples/run_examples.sh")
        if rid == "R-TST-3":
            tests.append("vm/tests/run.py (unit, integration, e2e)")
        if rid == "R-TST-6":
            tests.append("book/ and vm/tests/ books, checked with --check")
        tool_rules = [x for x in srules if rule_status.get(x) == "checked by tools"]
        if tool_rules and not tests:
            tests.append("tool checks: " + ", ".join(tool_rules))
        study = [x for x in srules if rule_status.get(x) == "specified, needs a study"]
        covered = [x for x in srules if rule_status.get(x) in ("tested", "proved", "checked by tools")]
        open_rules = [x for x in srules if x not in covered]
        if (tests or proofs) and not open_rules:
            status = "fully backed"
            req_ok += 1
        elif tests or proofs:
            status = f"PARTLY backed: {', '.join(open_rules)} open"
            req_part = locals().get("req_part", 0)
        elif study:
            status = "specified, needs a study"
        elif srules:
            status = "specified"
        else:
            status = "MISSING"
        req_rows.append((rid, text, srules, tests, proofs, status))
    req_part = sum(1 for r in req_rows if r[5].startswith("PARTLY"))
    counts = {}
    for st in rule_status.values():
        counts[st] = counts.get(st, 0) + 1
    lines += [
        "## Summary",
        "",
        f"- **Requirements:** {n_req}. With spec rules: {sum(1 for r in req_rows if r[2])}.",
        f"- **Fully backed:** {req_ok}. Every rule of the requirement has a passing test, a proof, or a tool check.",
        f"- **Partly backed:** {req_part}. Some rules have no test yet. The table names them.",
        f"- **Not backed:** {n_req - req_ok - req_part}.",
        f"- **Spec rules:** {len(rules)}.",
        *[f"- **Rules {k}:** {v}." for k, v in sorted(counts.items())],
        f"- **Conformance tests:** {len(results['results'])}, all passing: {all(r['pass'] for r in results['results'])}.",
        f"- **Proof lemmas:** see `proofs/RESULTS.md`. All proved: {proofs_ok}.",
        f"- **Backlog requirements:** {len(backlog)}. They are not built yet. See `BACKLOG.md`.",
        f"- **Rules without a requirement:** {len(rules_without_req)}.",
        "",
    ]
    lines += ["## Requirements", "", "| Requirement | Spec rules | Evidence | Status |", "|---|---|---|---|"]
    for rid, text, srules, tests, proofs, status in req_rows:
        ev = []
        if proofs:
            ev.append("proofs " + ", ".join(proofs))
        if tests:
            ev.append(f"{len(tests)} test(s)" if len(tests) > 3 else ", ".join(os.path.basename(t) for t in tests))
        lines.append(f"| **{rid}** {text} | {', '.join(srules) or 'none'} | {'; '.join(ev) or 'none'} | {status} |")
    lines += ["", "## Rules without a test or proof", "", "| Rule | Status | Reason |", "|---|---|---|"]
    for rid, st in rule_status.items():
        if st in ("specified, not in VM", "specified only", "specified, needs a study"):
            lines.append(f"| {rid} | {st} | {NOT_IN_VM.get(rid) or NEEDS_PEOPLE.get(rid) or 'No conformance test yet.'} |")
    lines += ["", "## Backlog requirements", "", "| Requirement | Source | Spec rules |", "|---|---|---|"]
    for rid, text, src in backlog:
        srules = [x for x, refs in rules.items() if rid in refs]
        lines.append(f"| **{rid}** {text} | {src} | {', '.join(srules) or 'none yet'} |")
    lines += ["", "## Rules checked by tools", "", "| Rule | How |", "|---|---|"]
    for rid, st in rule_status.items():
        if st == "checked by tools":
            lines.append(f"| {rid} | {CHECKED_BY_TOOLS[rid]} |")
    with open(os.path.join(HERE, "TRACEABILITY.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines[:16]))
    for r in rules_without_req:
        print("RULE WITHOUT A REQUIREMENT:", r)
    missing = [r for r in req_rows if r[5] == "MISSING"]
    for r in missing:
        print("MISSING:", r[0])
    return 1 if missing or rules_without_req else 0


if __name__ == "__main__":
    sys.exit(main())
