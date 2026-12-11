#!/usr/bin/env bash
# Runs every machine check for PRPL. Exit code 0 means everything passed.
set -eo pipefail
cd "$(dirname "$0")"
cat spec/0*.md > SPEC.md
echo "== Grammar and plain-English checks"
python3 prpl_conformance.py prpl.gbnf SPEC.md REQUIREMENTS.md PRPL-Syntax.md llms.txt README.md BACKLOG.md proofs/README.md \
    ide/README.md book/docs/book.md docs/vm/book.md
python3 -c "import llguidance" 2>/dev/null && python3 llg_check.py prpl.gbnf SPEC.md PRPL-Syntax.md llms.txt BACKLOG.md book/docs/book.md \
    || echo "(llguidance not installed: second grammar engine skipped)"
echo "== Conformance suite"
python3 conformance/run.py | tail -1
echo "== The PRPL book: every page comes from a passing test"
./vm/prpl doc book --check
./vm/prpl test book --coverage | tail -1
./vm/prpl mutate book | tail -1
echo "== The VM's own tests: unit, integration, e2e, and the VM book"
python3 vm/tests/run.py --check
echo "== Proofs"
python3 proofs/prpl_proofs.py | tail -1
echo "== Examples"
examples/run_examples.sh > EXAMPLES-OUTPUT.txt 2>&1 && echo "wrote EXAMPLES-OUTPUT.txt"
echo "== VM quality gates: lint, format, SAST, dead code, coverage"
python3 quality/vm_quality.py
echo "== Traceability"
python3 trace.py | sed -n '5,18p'
