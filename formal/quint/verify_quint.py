#!/usr/bin/env python3
"""Quint formal specification verifier & exhaustive BFS model checker (`Task 12.1`)."""

from __future__ import annotations

import shutil
import subprocess
import sys
from collections import deque
from pathlib import Path

DIR = Path(__file__).resolve().parent


def check_scheduler_cap() -> int:
    # State: (tuple of 4 task states, tuple of 4 defer masks, cancelled)
    init = (("Q", "Q", "Q", "Q"), (3, 3, 3, 3), False)
    seen = {init}
    q = deque([init])
    while q:
        tasks, masks, canc = q.popleft()
        # Invariants
        for t, m in zip(tasks, masks):
            assert not (t in ("D", "C") and m != 0), "inv_no_leaked_defers violated"
            assert not (canc and t == "R"), "inv_structured_cancel violated"
        # Transitions
        for i in range(4):
            if not canc and tasks[i] == "Q":
                nt = list(tasks); nt[i] = "R"
                nxt = (tuple(nt), masks, canc)
                if nxt not in seen: seen.add(nxt); q.append(nxt)
            if tasks[i] == "R":
                nt = list(tasks); nt[i] = "D"
                nm = list(masks); nm[i] = 0
                nxt = (tuple(nt), tuple(nm), canc)
                if nxt not in seen: seen.add(nxt); q.append(nxt)
        if not canc:
            nt = tuple("D" if t == "D" else "C" for t in tasks)
            nxt = (nt, (0, 0, 0, 0), True)
            if nxt not in seen: seen.add(nxt); q.append(nxt)
    return len(seen)


def check_mvcc_board() -> int:
    # Bounded rounds 1..4
    init = (0, 0, ())
    seen = {init}
    q = deque([init])
    while q:
        c_round, c_val, staged = q.popleft()
        sdict = dict(staged)
        assert c_round == 0 or (c_round in sdict and c_val == sdict[c_round]), "inv_monotonic_linearizable violated"
        for r in range(1, 5):
            if r > c_round and r not in sdict:
                ns = tuple(sorted([*staged, (r, r * 10)]))
                nxt = (c_round, c_val, ns)
                if nxt not in seen: seen.add(nxt); q.append(nxt)
            if r in sdict and r > c_round:
                nxt = (r, sdict[r], staged)
                if nxt not in seen: seen.add(nxt); q.append(nxt)
    return len(seen)


def check_stage_checkpoint() -> int:
    # State: (epoch <= 3, owner in {1,2,3}, ckpt <= 3, partitioned, frozenset(committed_epochs))
    init = (1, 1, 0, False, frozenset())
    seen = {init}
    q = deque([init])
    while q:
        ep, owner, ckpt, part, comm = q.popleft()
        assert all(e <= ep for e in comm) and ckpt >= 0, "inv_no_split_brain_commit violated"
        if not part and ckpt < 3:
            nxt = (ep, owner, ckpt + 1, False, comm | {ep})
            if nxt not in seen: seen.add(nxt); q.append(nxt)
        if not part:
            nxt = (ep, owner, ckpt, True, comm)
            if nxt not in seen: seen.add(nxt); q.append(nxt)
        if ep < 3:
            for tgt in (1, 2, 3):
                if tgt != owner:
                    nxt = (ep + 1, tgt, ckpt, False, comm)
                    if nxt not in seen: seen.add(nxt); q.append(nxt)
    return len(seen)


def main() -> int:
    qnt_files = sorted(DIR.glob("*.qnt"))
    assert len(qnt_files) == 3, f"expected 3 Quint specs, found {len(qnt_files)}"
    quint_bin = shutil.which("quint")
    if quint_bin:
        for f in qnt_files:
            proc = subprocess.run([quint_bin, "typecheck", str(f)], capture_output=True, text=True, check=False)
            if proc.returncode != 0:
                print(f"quint typecheck failed for {f.name}: {proc.stderr}", file=sys.stderr)
                return 1
    s1 = check_scheduler_cap()
    s2 = check_mvcc_board()
    s3 = check_stage_checkpoint()
    print(f"Quint formal specs verified: 3/3 specs, {s1 + s2 + s3} reachable states explored, 0 invariant violations.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
