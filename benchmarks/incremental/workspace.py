"""Time verified cold and edited builds in ten fresh copies of the payments workspace."""
from pathlib import Path
import json
from statistics import median
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from verify_native_units import Workspace, compiled, keys, require, sha


def trial(compiler, work, case_number):
    case = Workspace(compiler, work)
    before = case.build()
    cold = case.build_ns
    require(len(before) == 6 and compiled(before) == set(before), "expected six cold compilations")
    original, status, text, errors = case.execute()
    require(status == 0 and not errors and b"score=65" in text, "unexpected opening score")
    updated = 66 + case_number
    case.replace("risk", "let mut score = 5", f"let mut score = {updated - 60}")
    after = case.build()
    elapsed = case.build_ns
    changed = {name for name, key in keys(before).items() if keys(after).get(name) != key}
    require(set(before) == set(after) and compiled(after) == changed == {"__m1__risk_score"},
            f"unexpected edit invalidation {compiled(after)}")
    binary, status, result, errors = case.execute()
    require(binary != original and status == 0 and not errors, "invalid edited binary")
    require(result == text.replace(b"score=65", f"score={updated}".encode()), "stale payment calculation")
    return dict(cold_ns=cold, edited_ns=elapsed, score=updated, original=original, binary=binary,
                before=keys(before), after=keys(after))


def run(compiler, output):
    digest = sha(compiler)
    rows = []
    for case_number in range(10):
        with tempfile.TemporaryDirectory() as work:
            row = trial(compiler, Path(work), case_number)
            print(row["score"], row["cold_ns"], row["edited_ns"], flush=True)
            rows.append(row)
    require(digest == sha(compiler), "compiler changed during measurement")
    medians = {field: median(row[field] for row in rows) for field in ("cold_ns", "edited_ns")}
    print(medians)
    with output.open("x") as stream:
        json.dump(dict(compiler=digest, medians=medians, trials=rows), stream, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
