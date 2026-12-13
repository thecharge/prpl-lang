"""Prove the arithmetic invariants for a single fixed HTTP slot with two SMT solvers."""

import re
import subprocess
from pathlib import Path

source = (
    Path(__file__).resolve().parents[2] / "crates/prpl-backend-c11/c_src/http_fixed.c"
).read_text()
constants = dict(re.findall(r"(FX_[A-Z_]+) = (\d+)", source))
head, queue, reply = (
    int(constants[key]) for key in ("FX_HEAD", "FX_QUEUE", "FX_MAX_REPLY")
)
for expression in (
    "input[FX_HEAD + 1]",
    "output[FX_QUEUE]",
    "FX_HEAD - c->used",
    "FX_QUEUE - c->queued >= FX_MAX_REPLY",
    "c->queued += size",
    "c->used -= offset",
    "c->queued - c->sent",
    "c->sent += (size_t)n",
    "offset = c->closing ? c->used : (size_t)(end - c->input) + 4",
    "(size_t)n >= sizeof(cfg.reply)",
    "reply[FX_MAX_REPLY]",
):
    if expression not in source:
        raise ValueError(f"review model after runtime change to {expression}")

# Assumptions: successful recv/send respect the requested length. strstr found
# a four-byte delimiter in the used prefix. Every chosen reply fits its template.
initial = f"""
(set-logic QF_LIA)
(declare-const used Int)
(declare-const offset Int)
(declare-const end Int)
(declare-const received Int)
(declare-const queued Int)
(declare-const sent Int)
(declare-const written Int)
(declare-const size Int)
(assert (<= 0 offset used {head}))
(assert (<= 0 sent queued {queue}))
(assert (<= 1 size {reply}))
"""
checks = [
    (
        "receive + terminator",
        f"(<= 1 received (- {head} used))",
        f"(< 0 (+ used received) {head + 1})",
    ),
    (
        "consume delimiter + move suffix",
        "(and (<= offset end) (<= (+ end 4) used))",
        f"(and (< offset (+ end 4)) (<= 0 (- used (+ end 4)) {head}) (= (+ (+ end 4) (- used (+ end 4))) used))",
    ),
    (
        "close discards remainder",
        "(< offset used)",
        "(and (< offset used) (= (- used used) 0))",
    ),
    (
        "enqueue",
        f"(>= (- {queue} queued) {reply})",
        f"(and (<= 0 sent queued (+ queued size) {queue}) (< queued (+ queued size)))",
    ),
    (
        "partial write",
        "(<= 1 written (- queued sent))",
        "(and (< sent (+ sent written)) (<= (+ sent written) queued) (= (- queued (+ sent written)) (- (- queued sent) written)))",
    ),
]
# First check each precondition for reachability. Negating the postcondition
# must then be unsatisfiable. A one-byte weaker queue guard must be refutable.
query = initial
expected = []
for name, pre, post in checks:
    query += f"(push 1)\n(assert {pre})\n(check-sat)\n(assert (not {post}))\n(check-sat)\n(pop 1)\n"
    expected.extend(["sat", "unsat"])
query += f"(assert (>= (- {queue} queued) {reply - 1}))\n(assert (> (+ queued size) {queue}))\n(check-sat)\n"
expected.append("sat")
for command in (["z3", "-in"], ["cvc5", "--lang=smt2", "--incremental"]):
    result = subprocess.run(
        command, input=query, capture_output=True, text=True, timeout=30, check=True
    )
    if result.stdout.split() != expected:
        raise ValueError(result.stdout + result.stderr)
    print(
        command[0], "proved", [name for name, *_ in checks], "and detected weaker guard"
    )
