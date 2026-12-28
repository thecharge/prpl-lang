"""Cross-engine frame contracts and an independent pandas comparison."""

from concurrent.futures import ThreadPoolExecutor
import csv
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import pandas as pd

from prpl_assets import asset_text

CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language").resolve()
CASES = json.loads((FIXTURES / "frame.json").read_text())
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])


class Frames(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.case = self.root / "case.prpl"

    def invoke(self, *args):
        return subprocess.run(args, cwd=self.root, text=True, capture_output=True, timeout=120,
                              env=dict(os.environ, PRPL_NO_CACHE="1", UBSAN_OPTIONS="halt_on_error=1"))

    def verify(self, engine, source, answer):
        result = self.invoke(CLI, "run", "--level", "2", *engine, source)
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        self.assertEqual(result.stdout, "".join(line + "\n" for line in answer))

    def test_errors_then_recovery(self):
        jobs = [
            (idx, engine, code, expr)
            for idx, (engine, code, expr) in enumerate(
                (engine, code, expr)
                for engine in ENGINES
                for code, expressions in CASES["errors"].items()
                for expr in expressions
            )
        ]

        def run_one(job):
            idx, engine, code, expr = job
            case_file = self.root / f"err_{idx}.prpl"
            case_file.write_text(CASES["prefix"] + f"print({expr})\n")
            return job, self.invoke(CLI, "run", *engine, case_file)

        workers = min(16, max(4, os.cpu_count() or 8))
        with ThreadPoolExecutor(max_workers=workers) as pool:
            for (idx, engine, code, expr), result in pool.map(run_one, jobs):
                with self.subTest(engine=engine, expr=expr):
                    self.assertEqual((result.returncode, result.stdout), (3 if code == "E005" else 2, ""))
                    self.assertRegex(result.stderr, code + ".*line 5")
                    if expr.startswith("df.astype(df.read_csv"):
                        row = 3 if "NA\\n2147483648" in expr else 2 if "2\\nx" in expr else 1
                        self.assertIn(f"cannot convert column 'a' at row {row} ", result.stderr)
                    if "x+2147483647" in expr:
                        self.assertIn("cannot convert column 'n' at row 3 ", result.stderr)
            list(pool.map(lambda eng: self.verify(eng, FIXTURES / "modules/frame.prpl", CASES["lesson"]), ENGINES))

    def test_copy_and_nested_stores(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.case.write_text(asset_text("hooks/test_frame/nested_oob_store.prpl"))
                result = self.invoke(CLI, "run", *engine, self.case)
                self.assertEqual((result.returncode, result.stdout), (2, ""))
                self.assertRegex(result.stderr, "F003.*line 2")
                self.verify(engine, FIXTURES / "frame.prpl", CASES["operations"])

    def test_sanitized(self):
        targets = [
            ("frame.prpl", "operations"), ("frame_order.prpl", "order"),
            ("frame_groups.prpl", "groups"), ("frame_join.prpl", "join"),
            ("frame_csv.prpl", "csv"), ("frame_convert.prpl", "convert"),
            ("frame_reshape.prpl", "reshape"), ("frame_profile.prpl", "profile"),
            ("frame_rolling.prpl", "rolling"), ("frame_cases.prpl", "cases"),
            ("frame_parquet.prpl", "parquet"),
        ]
        workers = min(8, max(4, os.cpu_count() or 8))
        with ThreadPoolExecutor(max_workers=workers) as pool:
            list(pool.map(lambda pair: self.sanitize(FIXTURES / pair[0], CASES[pair[1]], pair[1]), targets))

    def sanitize(self, source, answer, tag="main"):
        c_file = f"{tag}.c"
        bin_file = f"./{tag}_bin"
        result = self.invoke(CLI, "build", "--level", "2", "--emit-c", source, "-o", c_file)
        self.assertEqual(result.returncode, 0, result.stderr)
        result = self.invoke("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                             "-no-pie", c_file, "-lm", "-pthread", "-o", bin_file)
        self.assertEqual(result.returncode, 0, result.stderr)
        result = self.invoke(bin_file)
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        self.assertEqual(result.stdout.splitlines(), answer)

    def test_named_callback(self):
        for body in ["print(x)\nreturn x", asset_text("hooks/test_frame/mut_callback_body.prpl"), "return x > 0"]:
            signature = "bool" if ">" in body else "int"
            program = f"fn bad(x: int): {signature} {{\n{body}\n}}\n"
            self.case.write_text(CASES["prefix"] + program + "print(df.apply(t,`n`,`i64`,`i64`,bad))\n")
            result = self.invoke(CLI, "run", "--vm", self.case)
            self.assertEqual((result.returncode, result.stdout), (3, ""))
            self.assertIn("E005", result.stderr)

    def test_convert(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_convert.prpl", CASES["convert"])

    def test_reshape_against_pandas(self):
        source = pd.DataFrame({
            "day": [(i * 3) % 7 for i in range(83)],
            "sku": ["zab"[i % 3] for i in range(83)],
            "units": pd.array([None if i % 11 == 0 else i - 40 for i in range(83)], dtype="Int64"),
        })
        source = source.loc[(source.day != 4) | (source.sku != "b")]
        raw = source.to_csv(index=False, na_rep="NA").replace("\n", "\\n")
        lines = ["use `std/frame` as df", f"let sales = df.read_csv([`{raw}`],[`i64`,`text`,`i64`],`NA`)"]
        expected = []

        def capture(table, name, reference):
            lines.append(f"print(df.values({table}, `{name}`), df.isna({table}, `{name}`))")
            data = json.dumps(reference.fillna(0).tolist())
            expected.append(f"{data} {json.dumps(reference.isna().tolist())}")

        for op in ("sum", "min", "max", "count", "mean"):
            wide = source.pivot_table(index="day", columns="sku", values="units", aggfunc=op)
            table = f"result_{op}"
            lines.append(f"let {table} = df.pivot_table(sales,`day`,`sku`,`units`,`{op}`)")
            for name in wide:
                capture(table, name, wide[name])
            if op == "sum":
                long = wide.reset_index().melt(id_vars=["day"], value_vars=["z","b","a"], var_name="variable")
                lines.append("let stack = df.melt(df.reset_index(result_sum,`day`),[`day`],[`z`,`b`,`a`])")
                for name in ("day", "variable", "value"):
                    capture("stack", name, long[name])
        self.case.write_text("\n".join(lines) + "\n")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, self.case, expected)

    def test_reshape(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_reshape.prpl", CASES["reshape"])

    def test_calendar_and_quartiles(self):
        lines = ["use `std/frame` as df"]
        expected = []
        for season, day, hours in [("spring", "2025-03-30", 23), ("fall", "2025-10-26", 25)]:
            start = pd.Timestamp(day, tz="Europe/Sofia")
            end = start + pd.DateOffset(days=1)
            times = pd.date_range(start - pd.Timedelta(hours=2), end + pd.Timedelta(hours=1), freq="h")
            series = pd.Series(1, index=times)
            result = series.resample("D").sum()
            self.assertEqual(result.tolist(), [2, hours, 2])
            stamps = [time.value // 1000000 for time in reversed(times)]
            lines.extend([f"let {season}_ts = df.column(`ts`, `i64`, {stamps}, {json.dumps([True]*len(stamps))})",
                          f"let {season} = df.new({list(range(len(stamps)))}, [`ts`], [{season}_ts])",
                          f"let {season}_days = df.resample({season},`ts`,`ts`,`day`,`Europe/Sofia`,`count`)",
                          f"print({season}_days.index, df.values({season}_days,`ts`))"])
            expected.append(f"{json.dumps(result.index.strftime('%Y-%m-%d').tolist())} {result.tolist()}")
        values = [5, -1, 0, 3, 10, 4, 20, -7, 9, 6]
        for i in range(2, len(values) + 1):
            raw = "\\n".join(map(str, values[:i]))
            lines.append(f"let t{i} = df.read_csv([`x\\n{raw}`],[`i64`],`NA`)")
            lines.append(f"print(df.values(df.describe(t{i},[`x`]),`x`))")
            expected.append(pd.Series(values[:i]).describe().tolist())
        self.case.write_text("\n".join(lines)+"\n")
        for engine in ENGINES:
            result = self.invoke(CLI, "run", "--level", "2", *engine, self.case)
            self.assertEqual((result.returncode, result.stderr), (0, ""))
            output = result.stdout.splitlines()
            self.assertEqual(output[:2], expected[:2])
            for line, want in zip(output[2:], expected[2:], strict=True):
                actual = json.loads(line)
                self.assertEqual(actual[:2] + actual[3:], want[:2] + want[3:])
                self.assertAlmostEqual(actual[2], want[2], delta=1e-13)

    def test_profile(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_profile.prpl", CASES["profile"])

    def test_window_chunks(self):
        x = pd.Series([7, 1, None, 2, -3, 0, None, 17, 8, None, None, 6, 9], dtype="Int64")
        raw = x.to_frame("x").to_csv(index=False, na_rep="NA").replace("\n", "\\n")
        lines = ["use `std/frame` as df", f"let t = df.read_csv([`{raw}`],[`i64`],`NA`)"]
        expected = []
        for op in ("sum", "min", "max", "mean"):
            want = getattr(x.rolling(5, min_periods=2), op)()
            for trial, stops in enumerate(([13], [1,2,2,4,9,13], [3,6,9,12,13])):
                carry = "df.head(t,0)"
                start = 0
                for part, end in enumerate(stops):
                    name = f"w_{op}_{trial}_{part}"
                    lines.append(f"let {name} = df.rolling(df.iloc(t,{start},{end}),`x`,5,2,`{op}`,{carry})")
                    lines.append(f"print(df.values({name}.result,`x`), df.isna({name}.result,`x`), {name}.carry.rows)")
                    values = want[start:end].fillna(0)
                    if op != "mean":
                        values = values.astype("int64")
                    expected.append(f"{values.tolist()} {json.dumps(want[start:end].isna().tolist())} {min(end,4)}")
                    carry = name + ".carry"
                    start = end
        self.case.write_text("\n".join(lines)+"\n")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, self.case, expected)

    def test_rolling(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_rolling.prpl", CASES["rolling"])

    def test_cases(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_cases.prpl", CASES["cases"])

    def test_parquet(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_parquet.prpl", CASES["parquet"])

    def test_csv(self):
        expected = [["Sofia, BG", "line one\nline two", "42", "true", "1.25", "2147483647"],
                    ["София", 'he said "yes"', None, "false", "-45.0", "-2147483648"],
                    ["Oslo", "", "0", "true", "0.0", None],
                    ["Lima", None, "9223372036854775807", None, None, "0"]]
        for engine in ENGINES:
            with self.subTest(engine=engine):
                result = self.invoke(CLI, "run", "--level", "2", *engine, FIXTURES / "frame_csv.prpl")
                self.assertEqual((result.returncode, result.stderr), (0, ""))
                self.assertEqual(result.stdout, "\n".join(CASES["csv"]) + "\n")
                raw = result.stdout.split("\n", 8)[-1][:-1]
                header, *rows = csv.reader(io.StringIO(raw), strict=True)
                self.assertEqual(header, ["city", "note", "amount", "paid", "ratio", "small"])
                self.assertEqual([[None if v=="NA" else v for v in row] for row in rows], expected)
                frame = pd.read_csv(io.StringIO(raw), dtype=str, na_values=["NA"], keep_default_na=False)
                self.assertEqual(frame.where(frame.notna(), None).values.tolist(), expected)

    def test_edges_against_pandas(self):
        labels = [i // 3 for i in range(35)]
        values = [i * 3 for i in range(len(labels))]
        valid = [i % 5 != 3 for i in range(len(labels))]
        df = pd.DataFrame({"n": pd.array(values, dtype="Int64")}, index=labels)
        df.loc[[not v for v in valid], "n"] = pd.NA
        lines = ["use `std/frame` as df", f"let c = df.column(`n`, `i64`, {values}, {json.dumps(valid)})",
                 f"let t = df.new({labels}, [`n`], [c])"]
        answers = []
        for n in [-200, -35, -33, -1, 0, 1, 2, 34, 35, 40]:
            for op in ("head", "tail"):
                lines.append(f"print(df.{op}(t,{n}).index)")
                answers.append(str(getattr(df, op)(n).index.tolist()))
        for start, stop in [(-50, 90), (5, 6), (0, 0), (1, -3), (33, 2), (-4, -1)]:
            lines.append(f"print(df.iloc(t,{start},{stop}).index)")
            answers.append(str(df.iloc[start:stop].index.tolist()))
        for start, stop in [(0, 11), (4, 4), (7, 2), (1, 10)]:
            lines.append(f"print(df.loc(t,{start},{stop}).index)")
            answers.append(str(df.loc[start:stop].index.tolist()))
        lines += ["print(df.values(df.dropna(t,[`n`]),`n`))", "print(df.values(df.fillna(t,`n`,-1),`n`))"]
        answers += [str(df.dropna()["n"].tolist()), str(df.fillna(-1)["n"].tolist())]
        self.case.write_text("\n".join(lines) + "\n")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, self.case, answers)

    def test_stable_group_order(self):
        keys = [i * 13 % 19 for i in range(129)]
        valid = [i % 7 != 2 for i in range(129)]
        labels = list(reversed(range(129)))
        df = pd.DataFrame({"n": pd.array(keys, dtype="Int32")}, index=labels)
        df.loc[[not v for v in valid], "n"] = pd.NA
        lines = ["use `std/frame` as df", f"let c = df.column(`n`, `i32`, {keys}, {json.dumps(valid)})",
                 f"let t = df.new({labels}, [`n`], [c])"]
        answers = []
        for asc in (True, False):
            lines.append(f"print(df.sort_values(t, `n`, {json.dumps(asc)}).index)")
            answers.append(str(df.sort_values("n", kind="stable", ascending=asc).index.tolist()))
        for keep in ("first", "last", "none"):
            lines.append(f"print(df.drop_duplicates(t, [`n`], `{keep}`).index)")
            answers.append(str(df.drop_duplicates(keep=False if keep == "none" else keep).index.tolist()))
        for include in (True, False):
            lines.append(f"print(df.values(df.value_counts(t, `n`, {json.dumps(include)}), `count`))")
            answers.append(str(df["n"].value_counts(dropna=not include).tolist()))
        self.case.write_text("\n".join(lines) + "\n")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_order.prpl", CASES["order"])
                self.verify(engine, self.case, answers)

    def test_group_reductions(self):
        rows = list(range(97))
        inputs = {name: [i % p for i in rows] for name, p in [("city", 3), ("site", 5), ("value", 11)]}
        lines = ["use `std/frame` as df"]
        df = pd.DataFrame(inputs, dtype="Int32")
        for (name, data), period in zip(inputs.items(), (7, 4, 9), strict=True):
            valid = [i % period != 0 for i in rows]
            df.loc[[not v for v in valid], name] = pd.NA
            lines.append(f"let {name} = df.column(`{name}`, `i32`, {data}, {json.dumps(valid)})")
        lines.append(f"let t = df.new({rows}, [`city`,`site`,`value`], [city,site,value])")
        answers = []
        for i, include in enumerate((True, False)):
            grouped = df.groupby(["city", "site"], sort=False, dropna=not include)
            lines.append(f"let g{i} = df.groupby(t, [`city`,`site`], {json.dumps(include)})")
            lines.append(f"print(g{i}.sizes)")
            answers.append(str(grouped.size().tolist()))
            lines.append(f"let r{i} = df.agg(g{i}, `value`, [`count`,`sum`,`min`,`max`])")
            for op in ("count", "sum", "min", "max"):
                lines.append(f"print(df.values(r{i},`{op}`))")
                answers.append(str(getattr(grouped["value"], op)().fillna(0).tolist()))
        self.case.write_text("\n".join(lines) + "\n")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_groups.prpl", CASES["groups"])
                self.verify(engine, self.case, answers)

    def test_ordered_merge(self):
        lines = ["use `std/frame` as df"]
        frames = []
        for name, keys in [("a", [-5]*8+[0]*61+[7,8,9]+[None]*4),
                           ("b", [-5]*2+[-3]+[0]*9+[1,2,7]+[None]*2)]:
            ids = list(range(1,len(keys)+1))
            frames.append(pd.DataFrame({"k":pd.array(keys,dtype="Int64"),name:ids}))
            raw = frames[-1].to_csv(index=False,na_rep="NA").replace("\n","\\n")
            lines.append(f"let {name} = df.read_csv([`{raw}`],[`i64`,`i64`],`NA`)")
        expected = []
        for mode in ("inner","left","right","outer"):
            lines.append(f"let j_{mode} = df.merge(a,b,[`k`],`{mode}`)")
            order = ["b","a"] if mode=="right" else ["a","b"]
            pairs = frames[0].merge(frames[1],how=mode,on="k",sort=False).sort_values(order)
            for name in ("a","b","k"):
                lines.append(f"print(df.values(j_{mode},`{name}`))")
                lines.append(f"print(df.isna(j_{mode},`{name}`))")
                expected.append(str(pairs[name].fillna(0).astype(int).tolist()))
                expected.append(json.dumps(pairs[name].isna().tolist()))
        self.case.write_text("\n".join(lines)+"\n")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine,self.case,expected)
        self.sanitize(self.case,expected)

    def test_joins(self):
        lines = ["use `std/frame` as df"]
        dfs = []
        for name, n, p in [("a", 39, 7), ("b", 31, 5)]:
            keys = [(i * 13) % p + int(name == "b") * 3 for i in range(n)]
            valid = [i % 7 != 3 for i in range(n)]
            ids = list(range(1, n + 1))
            df = pd.DataFrame({"k": pd.array(keys, dtype="Int32"), name: ids})
            df.loc[[not v for v in valid], "k"] = pd.NA
            dfs.append(df)
            lines.append(f"let key_{name} = df.column(`k`,`i32`,{keys},{json.dumps(valid)})")
            lines.append(f"let col_{name} = df.column(`{name}`,`i64`,{ids},{json.dumps([True]*n)})")
            lines.append(f"let {name} = df.new({ids}, [`k`,`{name}`], [key_{name}, col_{name}])")
        answers = []
        for mode in ("left", "right", "inner", "outer"):
            lines.append(f"let j_{mode} = df.merge(a, b, [`k`], `{mode}`)")
            rows = dfs[0].merge(dfs[1], how=mode, on="k", sort=False)
            first, second = ("b", "a") if mode == "right" else ("a", "b")
            rows = rows.sort_values([first, second], na_position="last")
            for name in ("a", "b"):
                lines.append(f"print(df.values(j_{mode},`{name}`))")
                answers.append(str(rows[name].fillna(0).astype(int).tolist()))
            lines.append(f"print(df.isna(j_{mode},`k`))")
            answers.append(json.dumps(rows.k.isna().tolist()))
        self.case.write_text("\n".join(lines) + "\n")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(engine, FIXTURES / "frame_join.prpl", CASES["join"])
                self.verify(engine, self.case, answers)

    def test_devices(self):
        result = self.invoke(CLI, "build", "--mcu", "esp32c61", FIXTURES / "modules/frame.prpl", "-o", "bad.o")
        self.assertIn("E015", result.stderr)
        self.assertIn("std/frame", result.stderr)
        self.assertFalse((self.root / "bad.o").exists())
        self.case.write_text(asset_text("hooks/test_frame/gpu_reject.prpl"))
        result = self.invoke(CLI, "check", "--level", "3", self.case)
        self.assertIn("E022", result.stderr)


if __name__ == "__main__":
    unittest.main()
