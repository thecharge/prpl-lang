#!/usr/bin/env python3
"""E2E Python / pytest verification of native PyO3 `prpl_native` + Apache Parquet/Arrow interop (`Task 11.6`)."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

import prpl_native  # Built by `cargo build -p prpl-interop --features python`

PERSON_SCHEMA = """
type Person = {
    name: text(1, 50)
    age: int(0, 150)
    score: float
    city: text = `unknown`
}
let _marker = 1
"""


class TestPrplPyO3AndParquet(unittest.TestCase):
    def test_in_process_prpl_execution_and_type_checking(self) -> None:
        out = prpl_native.run_prpl(
            'let xs = [10, 20, 30]\nlet mut s = 0\nfor x in xs {\n    s += x\n}\nprint(`sum={s}`)\n'
        )
        self.assertEqual(out, "sum=60\n")

        diags = prpl_native.check_prpl('let bad: int = `not_an_int`\n')
        self.assertTrue(any("E005" in d for d in diags), f"expected E005, got {diags}")

    def test_zero_copy_parquet_and_arrow_validation(self) -> None:
        batch = {
            "columns": {
                "name": {"Utf8": ["Ada", "Bo", "Lin"]},
                "age": {"Int64": [36, 12, 44]},
                "score": {"Float64": [98.5, 81.0, 92.25]},
            }
        }
        with tempfile.TemporaryDirectory(prefix="prpl_pq_py_") as tmp:
            pq_path = str(Path(tmp) / "people.parquet")
            written = prpl_native.write_parquet_json(pq_path, json.dumps(batch))
            self.assertEqual(written, 3)
            # Verify genuine Apache Parquet magic header `PAR1`
            raw = Path(pq_path).read_bytes()
            self.assertEqual(raw[:4], b"PAR1")
            self.assertEqual(raw[-4:], b"PAR1")

            report = json.loads(
                prpl_native.validate_parquet_as(PERSON_SCHEMA, "Person", pq_path)
            )
            self.assertEqual(report["rows_validated"], 3)
            self.assertEqual(report["defaulted_fields"], ["city"])

            # Out-of-bounds age must raise ValueError from Rust Parquet validator
            bad_batch = {
                "columns": {
                    "name": {"Utf8": ["Ada", "Bo"]},
                    "age": {"Int64": [36, 999]},
                    "score": {"Float64": [98.5, 81.0]},
                }
            }
            bad_pq = str(Path(tmp) / "bad.parquet")
            prpl_native.write_parquet_json(bad_pq, json.dumps(bad_batch))
            with self.assertRaises(ValueError) as ctx:
                prpl_native.validate_parquet_as(PERSON_SCHEMA, "Person", bad_pq)
            self.assertIn("999", str(ctx.exception))


if __name__ == "__main__":
    unittest.main(verbosity=2)
