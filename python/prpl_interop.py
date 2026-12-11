"""Python interop module for executing PRPL programs and validating columnar data (`Task 11.6`)."""

from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path


def run_prpl(source: str, prpl_bin: str = "prpl") -> str:
    """Run PRPL source via the native/VM toolchain and return deterministic stdout."""
    with tempfile.TemporaryDirectory(prefix="prpl_py_") as tmp:
        p = Path(tmp) / "script.prpl"
        p.write_text(source, encoding="utf-8")
        proc = subprocess.run(
            [prpl_bin, "run", "--vm", str(p)],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"prpl failed ({proc.returncode}): {proc.stderr or proc.stdout}")
        return proc.stdout


def validate_columnar_records(schema: dict[str, dict[str, object]], columns: dict[str, list[object]]) -> int:
    """Validate Arrow/Parquet-style columnar dict against PRPL bounds in Python without row copying."""
    row_count = len(next(iter(columns.values()), []))
    for name, spec in schema.items():
        if name not in columns:
            if "default" in spec:
                continue
            raise ValueError(f"missing required column '{name}'")
        vals = columns[name]
        if len(vals) != row_count:
            raise ValueError(f"column '{name}' length mismatch")
        kind = spec["type"]
        for i, v in enumerate(vals):
            if kind == "int":
                if not isinstance(v, int):
                    raise TypeError(f"row {i} {name}: expected int")
                lo, hi = spec.get("min"), spec.get("max")
                if (lo is not None and v < lo) or (hi is not None and v > hi):
                    raise ValueError(f"row {i} {name}={v} out of bounds [{lo}, {hi}]")
            elif kind == "text":
                if not isinstance(v, str):
                    raise TypeError(f"row {i} {name}: expected str")
                lo, hi = spec.get("min"), spec.get("max")
                if (lo is not None and len(v) < lo) or (hi is not None and len(v) > hi):
                    raise ValueError(f"row {i} {name} length {len(v)} out of bounds")
    return row_count


if __name__ == "__main__":
    print(json.dumps({"interop": "prpl_py_ready"}))
