"""Python interop module for executing PRPL programs and validating columnar data (`Task 11.6`)."""

from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

if __package__:
    from . import prpl_interop_messages as messages
else:
    import prpl_interop_messages as messages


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
            raise RuntimeError(messages.EXECUTION_FAILED.format(proc.returncode, proc.stderr or proc.stdout))
        return proc.stdout


def _validate_column(name: str, spec: dict[str, object], values: list[object]) -> None:
    kind = spec["type"]
    if kind not in ("int", "text"):
        return
    lo, hi = spec.get("min"), spec.get("max")
    for row, value in enumerate(values):
        if kind == "text":
            if not isinstance(value, str):
                raise TypeError(messages.EXPECTED_TYPE.format(row, name, "str"))
            magnitude = len(value)
        else:
            if not isinstance(value, int) or isinstance(value, bool):
                raise TypeError(messages.EXPECTED_TYPE.format(row, name, "int"))
            magnitude = value
        if (lo is not None and magnitude < lo) or (hi is not None and magnitude > hi):
            if kind == "text":
                raise ValueError(messages.TEXT_LENGTH.format(row, name, magnitude))
            raise ValueError(messages.INTEGER_RANGE.format(row, name, value, lo, hi))


def validate_columnar_records(schema: dict[str, dict[str, object]], columns: dict[str, list[object]]) -> int:
    """Validate Arrow/Parquet-style columnar dict against PRPL bounds in Python without row copying."""
    row_count = len(next(iter(columns.values()), []))
    for name, spec in schema.items():
        if name not in columns:
            if "default" in spec:
                continue
            raise ValueError(messages.MISSING_COLUMN.format(name))
        vals = columns[name]
        if len(vals) != row_count:
            raise ValueError(messages.COLUMN_LENGTH.format(name))
        _validate_column(name, spec, vals)
    return row_count


if __name__ == "__main__":
    print(json.dumps({"interop": "prpl_py_ready"}))
