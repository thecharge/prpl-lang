#!/usr/bin/env python3
"""Second opinion: match every prpl block with llguidance, an independent GBNF engine."""

import re
import sys
import llguidance as L


def read_text(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


grammar = L.grammar_from("gbnf", read_text(sys.argv[1]))
err = L.LLMatcher.validate_grammar(grammar)
if err:
    sys.exit("grammar invalid: " + str(err))
tok = L.LLTokenizer("byte")
FENCE = re.compile(r"^```prpl\s*\n(.*?)^```\s*$", re.S | re.M)
bad = n = 0
for path in sys.argv[2:]:
    for m in FENCE.finditer(read_text(path)):
        n += 1
        block = m.group(1)
        mt = L.LLMatcher(tok, grammar)
        toks = tok.tokenize_str(block)
        ok = True
        for i, t in enumerate(toks):
            if not mt.consume_token(t):
                ok = False
                pre = block[:i]
                print("   at line", pre.count("\n") + 1, repr(pre.splitlines()[-1] if pre.splitlines() else ""))
                break
        if ok and not mt.is_accepting():
            ok = False
        if not ok:
            bad += 1
            line = read_text(path).count("\n", 0, m.start()) + 2
            print(f"LLG FAIL {path}:{line}: {mt.get_error() or 'not accepting'}")
print(f"llguidance: {n} blocks, {bad} failures")
sys.exit(1 if bad else 0)
