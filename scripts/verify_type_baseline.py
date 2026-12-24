#!/usr/bin/env python3
"""T7.1 non-increasing unresolved type inference gate across repository examples."""
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BASELINE_PATH = ROOT / "tests/hooks/type_inference_baseline.json"


def measure(cli: Path) -> dict:
    files = sorted(
        p for p in (ROOT / "tests/language/examples").glob("*.prpl")
        if not p.name.endswith("_test.prpl")
    )
    total_checked = 0
    total_any = 0
    total_unresolved = 0
    per_file = {}
    for f in files:
        r = subprocess.run(
            [str(cli), "check", "--level", "2", "--types", "--json", str(f)],
            capture_output=True, text=True, check=False,
        )
        dec = json.JSONDecoder()
        obj, _ = dec.raw_decode(r.stdout.lstrip())
        c = obj.get("checked", 0)
        a = obj.get("any", 0)
        u = obj.get("unresolved", 0)
        total_checked += c
        total_any += a
        total_unresolved += u
        per_file[f.name] = {"checked": c, "any": a, "unresolved": u}
    return {
        "files": len(files),
        "checked": total_checked,
        "any": total_any,
        "unresolved": total_unresolved,
        "per_file": per_file,
    }


def main() -> int:
    cli = Path(sys.argv[1]).resolve()
    update = "--update" in sys.argv[2:]
    current = measure(cli)
    if update or not BASELINE_PATH.exists():
        BASELINE_PATH.write_text(json.dumps(current, indent=2, sort_keys=True) + "\n")
        print(f"Wrote baseline: checked={current['checked']} any={current['any']} unresolved={current['unresolved']}")
        return 0
    baseline = json.loads(BASELINE_PATH.read_text())
    if current["unresolved"] > baseline["unresolved"]:
        print(
            f"FAIL: unresolved types regressed from {baseline['unresolved']} to {current['unresolved']}",
            file=sys.stderr,
        )
        return 1
    print(
        f"OK: checked={current['checked']} any={current['any']} "
        f"unresolved={current['unresolved']} (baseline <= {baseline['unresolved']})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
