"""Doc-test kit for the VM's own tests. Each case is a test and a page (S-KB rules, applied to the VM)."""

import inspect
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))

from prplvm import docgen  # noqa: E402

CASES = []
TIERS = ("unit", "integration", "e2e")


class Doc:
    """What a case shows on its page. `show` adds a line to the output."""

    def __init__(self):
        self.lines = []

    def show(self, label, value):
        self.lines.append(f"{label}: {value}")
        return value


def case(path, tier):
    """Mark a function as a test case and a page of the VM book."""
    assert tier in TIERS, tier

    def deco(fn):
        CASES.append({"path": path, "tier": tier, "fn": fn})
        return fn

    return deco


def factories_used(fn, module):
    """Factory functions from factories.py that a case calls, directly or not, in source order."""
    import factories

    names = {n for n, f in vars(factories).items() if inspect.isfunction(f) and f.__module__ == "factories"}
    seen, work = set(), [fn]
    while work:
        src = inspect.getsource(work.pop())
        for n in names:
            if n not in seen and re.search(rf"\b{n}\(", src):
                seen.add(n)
                work.append(getattr(factories, n))
    return sorted(seen, key=lambda n: inspect.getsourcelines(getattr(factories, n))[1])


def run_case(c):
    doc = Doc()
    t0 = time.perf_counter()
    try:
        c["fn"](doc)
        status, detail = "pass", ""
    except AssertionError as e:
        status, detail = "fail", f"assert failed: {e}"
    except Exception as e:  # a crash is a failure too
        status, detail = "fail", f"{type(e).__name__}: {e}"
    return status, detail, "\n".join(doc.lines) + ("\n" if doc.lines else ""), time.perf_counter() - t0


def page_of(c, output):
    import factories

    fn = c["fn"]
    doc = inspect.getdoc(fn) or ""
    prose = doc.splitlines()
    if not prose or not prose[0].startswith("# "):
        raise ValueError(f"E039: the case {fn.__name__} has no title. Start its docstring with '# Title'.")
    for sent in docgen.long_sentences(prose):
        raise ValueError(f"E039: a sentence in {fn.__name__} has more than 20 words: {sent}")
    if not all(docgen.SEGMENT.match(s) for s in c["path"].split("/")):
        raise ValueError(f"E038: the path {c['path']} has the wrong form")
    src = inspect.getsource(fn)
    src = "\n".join(line for line in src.splitlines() if not line.startswith("@case("))
    src = re.sub(r'\n    """.*?"""\n', "\n", src, count=1, flags=re.S)
    helpers = [inspect.getsource(getattr(factories, n)).rstrip() for n in factories_used(fn, factories)]
    page = {
        "path": c["path"],
        "title": prose[0][2:].strip(),
        "prose": "\n".join(prose[1:]).strip(),
        "recipe": src.rstrip(),
        "helpers": helpers,
        "output": output,
        "test": fn.__name__,
        "file": os.path.basename(inspect.getsourcefile(fn)),
        "line": inspect.getsourcelines(fn)[1],
        "lang": "python",
        "tier": c["tier"],
        "helpers_note": "The recipe uses these factories from `factories.py`.",
        "verified": f"Tier: {c['tier']}. It passed with every other test of the VM.",
    }
    page["fingerprint"] = docgen.fingerprint(page)
    return page
