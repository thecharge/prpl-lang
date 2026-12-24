"""Exercise PRPL's own bytes and the independent Apache Arrow implementation."""

import io
import math
import unittest

import pyarrow as pa
import pyarrow.parquet as pq

import test_frame as runner


def encode(table, **options):
    data = io.BytesIO()
    pq.write_table(table, data, store_schema=False, **options)
    return data.getvalue()


def source(raw, columns="[]"):
    return ("use `std/frame` as df\nuse `std/bytes` as bytes\n"
            f"let raw = bytes.from_hex(`{raw.hex()}`) or []\n"
            f"let decoded = df.read_parquet(raw,{columns})\n")


class Exchange(unittest.TestCase):
    setUp = runner.Frames.setUp
    invoke = runner.Frames.invoke
    sanitize = runner.Frames.sanitize

    def execute(self, engine, program):
        self.case.write_text(program)
        result = self.invoke(runner.CLI, "run", "--level", "2", *engine, self.case)
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        return result.stdout.splitlines()

    def test_nullable_projection_and_export(self):
        table = pa.table({"a": pa.array([0, None], pa.int32()), "b": pa.array([3, None], pa.int32())})
        raw = encode(table, use_dictionary=False, compression=None, row_group_size=1)
        program = source(raw, "[`b`]") + """print(decoded.names, df.values(decoded,`b`), df.isna(decoded,`b`))
let t = df.read_csv([`a,b\\n0,3\\nNA,NA`],[`i32`,`i32`],`NA`)
print(bytes.to_hex(df.to_parquet(t)))
"""
        files = []
        for engine in runner.ENGINES:
            projection, hex_file = self.execute(engine, program)
            self.assertEqual(projection, '["b"] [3, 0] [false, true]')
            files.append(bytes.fromhex(hex_file))
            out = pq.read_table(io.BytesIO(files[-1]), use_threads=False)
            self.assertEqual(out.schema, table.schema)
            self.assertEqual(out.to_pydict(), {"a": [0, None], "b": [3, None]})
        self.assertEqual(len(set(files)), 1)
        self.sanitize(self.case, [projection, hex_file])

    def test_external_mixed_pages(self):
        schema = pa.schema([pa.field("id", pa.int64(), nullable=False), ("flag", pa.bool_()),
                            ("reading", pa.float64()), ("word", pa.string()), ("absent", pa.int32())])
        rows = 2053
        table = pa.Table.from_arrays([
            pa.array(range(rows), type=pa.int64()),
            pa.array(([True, False, None]*rows)[:rows]),
            pa.array(([-0.0, math.nan, 1.25, None]*rows)[:rows]),
            pa.array((["", "София", None]*rows)[:rows]),
            pa.nulls(rows, type=pa.int32()),
        ], schema=schema)
        raw = encode(table, use_dictionary=False, compression=None, row_group_size=2049,
                     data_page_size=100, write_batch_size=111)
        names = ["word","absent","flag","id","reading"]
        projection = "[" + ",".join(f"`{name}`" for name in names) + "]"
        program = source(raw, projection) + "print(bytes.to_hex(df.to_parquet(decoded)))\n"
        for engine in runner.ENGINES:
            with self.subTest(engine=engine):
                [encoded] = self.execute(engine, program)
                copy = pq.read_table(io.BytesIO(bytes.fromhex(encoded)), use_threads=False)
                self.assertEqual(copy.column_names, names)
                for name in names[:-1]:
                    self.assertEqual(copy[name].to_pylist(), table[name].to_pylist())
                for i, x in enumerate(copy["reading"].to_pylist()):
                    if i % 4 == 1:
                        self.assertTrue(math.isnan(x))
                    elif i % 4 == 0:
                        self.assertEqual(math.copysign(1, x), -1)
                    else:
                        self.assertEqual(x, table["reading"][i].as_py())

    def test_bad_pages_before_valid_read(self):
        table = pa.table({"a": pa.array([1, None], pa.int32())})
        good = encode(table, use_dictionary=False, compression=None)
        words = encode(pa.table({"a": ["word"]}), use_dictionary=False, compression=None)
        string_tag = bytes.fromhex("4c1c0000")
        self.assertEqual(words.count(string_tag), 1)
        conflicting = words.replace(string_tag, bytes.fromhex("4c4c0000"))
        broken = [good[:4] + b"\xff"*10 + good[14:], good[:-8] + b"\xff"*4 + good[-4:],
                  conflicting,
                  encode(table, use_dictionary=True, compression=None),
                  encode(table, use_dictionary=False, compression="snappy"),
                  encode(table, use_dictionary=False, compression=None, data_page_version="2.0")]
        for engine in runner.ENGINES:
            for raw in broken:
                self.case.write_text(source(raw) + "print(decoded.rows)\n")
                result = self.invoke(runner.CLI, "run", *engine, self.case)
                self.assertEqual((result.returncode, result.stdout), (2, ""))
                self.assertRegex(result.stderr, "F009.*line 4")
            self.assertEqual(self.execute(engine, source(good) + "print(decoded.rows)\n"), ["2"])


if __name__ == "__main__":
    unittest.main()
