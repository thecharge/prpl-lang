"""Check both the value returned by std/log and the serialized log stream."""
import json
from pathlib import Path
import unittest

from instrumented import MEMORY_ENGINES, instrumented
from trust import Paired


EVENT = r"""use `std/log`
let marker = `fixture`
let child = { ToKen: marker, label: `safe\n\"q\"` }
let line = log.info(`event`, { nested: child, rows: [child, child], safe: 17 })
print(line)
print(child.ToKen == marker)
"""
BATCH = r"""use `std/log`
for i in 0..400 cap 8 {
   let item = { token: `value{i}`, label: `ok\t{i}` }
   let _ = log.info(`item`, { row: i, nested: [item, item], extra: `é`.repeat(1500) })
}
"""
MODES = [("--vm",), (), ("--optimize",)]


class LogFields(Paired):
    def execute(self, binary, mode, source):
        self.env["PRPL_LOG_LEVEL"] = "info"
        (self.work / "main.prpl").write_text(source)
        return self.invoke(binary, "run", "--level", "2", *mode, "main.prpl")

    def check_event(self, binary, mode, expected, source=EVENT, key="ToKen"):
        out, err = self.execute(binary, mode, source)
        lines = out.splitlines()
        self.assertEqual(lines[-1], "true")
        result = json.loads(lines[-2])
        self.assertEqual(result["msg"], "event")
        self.assertEqual(result["safe"], 17)
        child = {key: expected, "label": 'safe\n"q"'}
        self.assertEqual(result["nested"], child)
        self.assertEqual(result["rows"], [child, child])
        if expected != "fixture":
            self.assertNotIn("fixture", out + err)
        self.assertEqual(len(lines), 3 if mode == ("--vm",) else 2)
        emitted = lines[0] if mode == ("--vm",) else err.strip()
        self.assertEqual(json.loads(emitted), result)

    def test_obs2(self):
        for mode in MODES:
            with self.subTest(mode=mode):
                self.check_event(self.previous, mode, "[REDACTED]" if mode == ("--vm",) else "fixture")
                self.check_event(self.cli, mode, "[REDACTED]")
                self.check_event(self.cli, mode, "fixture", EVENT.replace("ToKen", "note"), "note")

    def test_keys_and_ordinary_json(self):
        keys = ["password", "passwd", "secret", "token", "api_key", "apikey", "authorization",
                "private_key", "access_key", "client_secret", "x" * 70 + "ToKeN"]
        fields = ", ".join(f"{key}: marker" for key in keys)
        source = """use `std/log`
use `std/json`
let marker = `private-fixture`
let item = { """ + fields + """ }
let _ = log.warn(`nested`, { outer: [[item], [item]], password: item })
print(json.format(item))
"""
        for mode in MODES:
            with self.subTest(mode=mode):
                out, err = self.execute(self.cli, mode, source)
                ordinary = json.loads(out.splitlines()[-1])
                self.assertEqual(ordinary, dict.fromkeys(keys, "private-fixture"))
                line = out.splitlines()[0] if mode == ("--vm",) else err.strip()
                self.assertNotIn("private-fixture", line)
                record = json.loads(line)
                self.assertEqual(record["password"], "[REDACTED]")
                child = dict.fromkeys(keys, "[REDACTED]")
                self.assertEqual(record["outer"], [[child], [child]])

    def test_escaped_zero_fields(self):
        source = r"""use `std/log`
use `std/json`
let item = json.decode(`\{"a\\u0000ToKen":"fixture","a\\u0000ok":"z\\u0000b"}`) or exit `bad`
let msg = json.decode(`"a\\u0000b"`) or exit `bad`
let first = log.warn(msg, item)
let second = log.warn(msg, {nested: item})
print(first)
print(second)
"""
        safe = {"a\0ToKen": "[REDACTED]", "a\0ok": "z\0b"}
        for mode in MODES:
            with self.subTest(mode=mode):
                out, err = self.execute(self.cli, mode, source)
                output = out.splitlines()
                self.assertNotIn("fixture", out + err)
                emitted = (output[:2] if mode == ("--vm",) else err.splitlines())
                self.assertEqual(emitted, output[-2:])
                top, nested = map(json.loads, emitted)
                self.assertEqual(top["msg"], "a\0b")
                self.assertEqual(nested["nested"], safe)
                self.assertEqual({key: top[key] for key in safe}, safe)

    def test_batch(self):
        for mode in MODES:
            with self.subTest(mode=mode):
                out, err = self.execute(self.cli, mode, BATCH)
                self.check_rows(out if mode == ("--vm",) else err)

    def test_native_workers(self):
        self.env["PRPL_LOG_LEVEL"] = "info"
        source = BATCH.replace("for i in 0..400 cap 8", "fn record_event(i: int)")
        (self.work / "main.prpl").write_text(source + "record_event(0)\n")
        test = Path(__file__).with_name("log_workers.c").resolve()
        for engine in MEMORY_ENGINES:
            with self.subTest(engine=engine):
                result = instrumented(self.cli, self.work / "main.prpl", self.env, engine, test)
                self.assertEqual(result.returncode, 0, result.stderr[-1024:])
                self.assertEqual(result.stdout, "")
                self.check_rows(result.stderr)

    def check_rows(self, text):
        rows = text.splitlines()
        self.assertEqual(len(rows), 400)
        seen = set()
        for line in rows:
            obj = json.loads(line)
            row = obj["row"]
            self.assertNotIn(row, seen)
            seen.add(row)
            self.assertEqual(obj["extra"], "é" * 1500)
            self.assertEqual(obj["nested"], [{"token": "[REDACTED]", "label": f"ok\t{row}"}] * 2)
        self.assertEqual(seen, set(range(400)))


if __name__ == "__main__":
    unittest.main()
