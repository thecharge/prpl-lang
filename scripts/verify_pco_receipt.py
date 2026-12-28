#!/usr/bin/env python3
"""Independent Proof-Carrying Optimization (PCO) receipt verifier (Task 9.6).

Checks every certificate emitted by `prpl build --emit-pco <path>` and fails
closed if any `selected: true` entry has `evidence != "Proved"`, if any
non-Proved entry is selected, or if counts/schema are tampered.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

VALID_EVIDENCE = {"Proved", "Bounded", "Tested", "Unknown", "Failed"}
VALID_KINDS = {
    "RegionRewind",
    "BoundsCheckElision",
    "PureStreamFusion",
    "StorageReuse",
}


def verify_receipt(data: Any) -> list[str]:
    """Validate a parsed PCO receipt dict and return a list of violations."""
    errors: list[str] = []
    if not isinstance(data, dict):
        return ["receipt root must be a JSON object"]
    if data.get("schema_version") != 1:
        errors.append(f"unsupported schema_version: {data.get('schema_version')!r}")
    certs = data.get("certificates")
    if not isinstance(certs, list):
        return errors + ["certificates must be a JSON array"]

    selected_count = 0
    fallback_count = 0
    for idx, cert in enumerate(certs):
        if not isinstance(cert, dict):
            errors.append(f"certificate[{idx}] must be an object")
            continue
        kind = cert.get("kind")
        evidence = cert.get("evidence")
        selected = cert.get("selected")
        if kind not in VALID_KINDS:
            errors.append(f"certificate[{idx}] invalid kind: {kind!r}")
        if evidence not in VALID_EVIDENCE:
            errors.append(f"certificate[{idx}] invalid evidence: {evidence!r}")
        if not isinstance(selected, bool):
            errors.append(f"certificate[{idx}] selected must be boolean: {selected!r}")
            continue
        if selected:
            selected_count += 1
            if evidence != "Proved":
                errors.append(
                    f"certificate[{idx}] ({kind} at {cert.get('function')}:{cert.get('site')}) "
                    f"is selected=true with non-Proved evidence={evidence!r}"
                )
        else:
            fallback_count += 1
            if evidence == "Proved":
                errors.append(
                    f"certificate[{idx}] has evidence='Proved' but selected=false"
                )

    if data.get("selected_count") != selected_count:
        errors.append(
            f"selected_count mismatch: declared {data.get('selected_count')!r}, actual {selected_count}"
        )
    if data.get("fallback_count") != fallback_count:
        errors.append(
            f"fallback_count mismatch: declared {data.get('fallback_count')!r}, actual {fallback_count}"
        )
    return errors


def run_self_test() -> int:
    """Verify both a sound receipt and a tampered Unknown+selected negative control."""
    valid_receipt = {
        "schema_version": 1,
        "selected_count": 1,
        "fallback_count": 1,
        "certificates": [
            {
                "kind": "RegionRewind",
                "function": "main",
                "site": "loop#0",
                "evidence": "Proved",
                "selected": True,
                "reason": "proved safe",
            },
            {
                "kind": "BoundsCheckElision",
                "function": "main",
                "site": "index#1",
                "evidence": "Unknown",
                "selected": False,
                "reason": "mutated array",
            },
        ],
    }
    valid_errors = verify_receipt(valid_receipt)
    if valid_errors:
        print(f"FAIL: valid receipt rejected: {valid_errors}", file=sys.stderr)
        return 1

    tampered = json.loads(json.dumps(valid_receipt))
    tampered["certificates"][1]["selected"] = True
    tampered["selected_count"] = 2
    tampered["fallback_count"] = 0
    tampered_errors = verify_receipt(tampered)
    if not tampered_errors:
        print("FAIL: tampered Unknown+selected receipt was accepted!", file=sys.stderr)
        return 1
    print(
        f"PASS: verify_pco_receipt self-test (valid OK; tampered rejected: {tampered_errors[0]})"
    )
    return 0


def main(argv: list[str]) -> int:
    if len(argv) == 2 and argv[1] == "--self-test":
        return run_self_test()
    if len(argv) != 2:
        print("usage: verify_pco_receipt.py <pco_receipt.json | --self-test>", file=sys.stderr)
        return 2
    path = Path(argv[1])
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        print(f"FAIL: cannot load {path}: {exc}", file=sys.stderr)
        return 1
    errors = verify_receipt(data)
    if errors:
        for err in errors:
            print(f"FAIL: {err}", file=sys.stderr)
        return 1
    print(
        f"PASS: {path} verified ({data['selected_count']} proved/selected, "
        f"{data['fallback_count']} fallback)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
