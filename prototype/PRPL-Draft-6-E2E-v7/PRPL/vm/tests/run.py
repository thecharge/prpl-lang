#!/usr/bin/env python3
"""Run the VM's own tests. Write the VM book only when every test passes.

python3 vm/tests/run.py [--tier unit|integration|e2e] [--check] [--out DIR] [--json]
"""

import argparse
import json
import os
import sys
import tomllib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import importlib  # noqa: E402
import kit  # noqa: E402

# Find test modules by name, so no tool can drop them as "unused imports".
for _name in sorted(n[:-3] for n in os.listdir(HERE) if n.startswith("test_") and n.endswith(".py")):
    importlib.import_module(_name)


def read_text(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


from prplvm import docgen  # noqa: E402


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--tier", choices=kit.TIERS)
    ap.add_argument("--check", action="store_true", help="exit 1 if the book on disk is out of date")
    ap.add_argument("--out", default=os.path.join(HERE, "..", "..", "docs", "vm"))
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--no-docs", action="store_true")
    a = ap.parse_args(argv)
    cases = [c for c in kit.CASES if a.tier is None or c["tier"] == a.tier]
    results, pages, failed = [], [], 0
    for c in cases:
        status, detail, output, secs = kit.run_case(c)
        results.append(
            {
                "tier": c["tier"],
                "path": c["path"],
                "name": c["fn"].__name__,
                "status": status,
                "detail": detail,
                "ms": round(secs * 1000, 1),
            }
        )
        if status != "pass":
            failed += 1
        else:
            pages.append(kit.page_of(c, output))
    by_tier = {t: [r for r in results if r["tier"] == t] for t in kit.TIERS}
    empty = [t for t, rs in by_tier.items() if not rs and (a.tier is None or a.tier == t)]
    if empty:  # a missing tier is a failure, not a smaller book
        print(f"FAIL no {', '.join(empty)} tests were found")
        return 1
    if a.json:
        print(json.dumps(results, indent=2))
    else:
        for r in results:
            if r["status"] != "pass":
                print(f"FAIL [{r['tier']}] {r['name']}\n     {r['detail']}")
        for t, rs in by_tier.items():
            if rs:
                print(f"{t}: {sum(1 for r in rs if r['status'] == 'pass')} of {len(rs)} pass")
    if failed:
        print(f"No pages were written. {docgen.plural(failed, 'test')} failed.")
        return 1
    if a.no_docs or a.tier:
        return 0
    with open(os.path.join(HERE, "kb.toml"), "rb") as f:
        kb = tomllib.load(f)
    for pg in pages:
        folder = "/".join(pg["path"].split("/")[:-1])
        if folder and folder not in kb["sections"]:
            print(f"E037: the section {folder} is not in vm/tests/kb.toml")
            return 3
    paths = [pg["path"] for pg in pages]
    if len(set(paths)) != len(paths):
        print("E038: two cases share a path")
        return 3
    pages.sort(key=lambda pg: pg["path"])
    files = docgen.render(kb, pages)
    out = os.path.abspath(a.out)
    old = {}
    if os.path.isdir(out):
        for d, _, names in os.walk(out):
            for n in names:
                if n.endswith((".md", ".json")):
                    full = os.path.join(d, n)
                    old[os.path.relpath(full, out)] = read_text(full)
    if a.check:
        drift = sorted(set(k for k in files if old.get(k) != files[k]) | (set(old) - set(files)))
        for k in drift:
            print(f"out of date: {k}")
        print("The VM book matches the tests." if not drift else f"{len(drift)} file(s) are out of date.")
        return 1 if drift else 0
    for k in set(old) - set(files):
        os.remove(os.path.join(out, k))
    for k, text in files.items():
        full = os.path.join(out, k)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(text)
    print(f"Wrote {docgen.plural(len(pages), 'page')} to {os.path.relpath(out)}/.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
