"""Reject serial lowering of independent vector stages in generated C11."""

from collections import Counter
from pathlib import Path
import re
import sys


def check(source):
    workers = Counter()
    if "#pragma message(PRPL_MSG_CAP_ORDERED)" in source:
        raise ValueError("Unexpected ordered cap fallback")
    for match in re.finditer(r"static void (_capw\d+)_run\([^\n]+\{(.*?)\n}", source, re.S):
        worker, body = match.groups()
        if f"prpl_cap_submit(&{worker}_job, {worker}_entry," not in source:
            raise ValueError(f"Missing pool submission for {worker}")
        for operation in ("pack_vector", "plan_links", "compute_reverse", "score", "score_cosine_norm", "segment_hits_coded"):
            if f"_{operation}(NULL," in body:
                workers[operation] += 1
    expected = Counter(pack_vector=1, plan_links=1, compute_reverse=1, score=1, score_cosine_norm=1, segment_hits_coded=1)
    pack = re.search(r"static prpl_val_t \w+_pack_vector\([^\n]+\{(.*?)\n}", source, re.S)
    if not pack or 'pv_std_array("quantize_sq8", 3,' not in pack[1]:
        raise ValueError("Missing packed array quantization")
    if workers != expected:
        raise ValueError(f"Expected {expected}, found {workers}")
    if "if (!pv_equal_byte_pair(" not in source:
        raise ValueError("Missing paired signed-byte product lowering")
    print("C11 worker pool submissions", dict(workers))


if __name__ == "__main__":
    check(Path(sys.argv[1]).read_text())
