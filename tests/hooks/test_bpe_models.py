"""Verify complete arrays against fixed independent IDs across all local engines."""

import copy
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unicodedata
import unittest


CLI = Path(sys.argv.pop(1)).resolve()
GPT2 = Path(sys.argv.pop(2)).resolve() if sys.argv[1:2] == ["--gpt2"] else None
if GPT2:
    sys.argv.pop(1)
FIXTURES = Path("tests/language/bpe")
MODEL = Path("examples/bpe_tokenizer/tokenizer.json").resolve()
REFERENCE = json.loads((FIXTURES / "project.json").read_text())


def quoted(text):
    return chr(96) + text.replace("\\", "\\\\").replace("{", "\\{").replace(
        "\n", "\\n").replace("\r", "\\r").replace("\t", "\\t").replace(chr(96), "\\`") + chr(96)


def models(root):
    original = json.loads(MODEL.read_bytes())["model"]
    for index, (field, stage, value) in enumerate([
        ("vocab", "model.vocab", {"a": 0, "b": 0}),
        ("vocab", "model.vocab", {"a": 0, "b": 2}),
        ("vocab", "model.vocab", {"a": -1}),
        ("vocab", "model.vocab", {"a": 4294967296}),
        ("vocab", "model.vocab", {"a": 0.1}),
        ("vocab", "model.vocab", {"a": 0}),
        ("merges", "model.merges[0]", [["missing", "a"]]),
        ("merges", "model.merges[1]", [original["merges"][0]] * 2),
        ("merges", "model.merges[0]", [["a", 9]]),
        ("merges", "model.merges[0]", [["a", "missing"]]),
        ("merges", "model.merges[0]", [["a", "a", "a"]]),
        ("type", "model.type", "WordPiece"),
    ]):
        invalid = copy.deepcopy(original)
        invalid[field] = value
        path = root / f"model-{index}.json"
        path.write_text(json.dumps({"model": invalid}, ensure_ascii=False))
        yield path, stage
    for index, (field, value, stage) in enumerate([
        ("normalizer", {"type": "NFKC"}, "normalizer"),
        ("decoder", {"type": "WordPiece"}, "decoder"),
        ("padding", {}, "padding"),
        ("truncation", {}, "truncation"),
        ("added_tokens", [{}], "added_tokens[0]"),
        ("post_processor", {"type": "TemplateProcessing"}, "post_processor"),
        ("pre_tokenizer", {"type": "Whitespace"}, "pre_tokenizer"),
        ("pre_tokenizer", {"type": "Sequence", "pretokenizers": [{}]}, "pre_tokenizer.pretokenizers[0]"),
    ]):
        doc = json.loads(MODEL.read_bytes())
        doc[field] = value
        path = root / f"pipeline-{index}.json"
        path.write_text(json.dumps(doc, ensure_ascii=False))
        yield path, stage
    doc = json.loads(MODEL.read_bytes())
    doc["pre_tokenizer"]["pretokenizers"][1]["use_regex"] = True
    path = root / "second-stage.json"
    path.write_text(json.dumps(doc, ensure_ascii=False))
    yield path, "pre_tokenizer.pretokenizers[1]"
    path = root / "oversize.json"
    with path.open("wb") as stream:
        stream.truncate(64 * 1024 * 1024 + 1)
    yield path, "file"


class Tokenizer(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def verify(self, lines, expected):
        path = self.root / "compare.prpl"
        path.write_text("\n".join(["use `std/bpe`", "use `std/json`", *lines, ""]))
        for mode in (["--vm"], [], ["--backend", "llvm"]):
            with self.subTest(mode=mode):
                output = subprocess.run([CLI, "run", *mode, path], text=True, capture_output=True, timeout=90)
                self.assertEqual(output.returncode, 0, output.stderr[:600])
                actual = output.stdout.splitlines()
                self.assertEqual(len(actual), len(expected), output.stdout[:220])
                for i, (row, value) in enumerate(zip(actual, expected, strict=True)):
                    self.assertEqual(json.loads(row), value, f"line {i}")

    def test_project(self):
        self.assertEqual(hashlib.sha256(MODEL.read_bytes()).hexdigest(), REFERENCE["sha256"])
        lines = [f"print(bpe.load(`{MODEL}`))", f"let h = bpe.load_handle(`{MODEL}`)"]
        expected = [2048]
        for case in REFERENCE["cases"]:
            value = quoted(case["text"])
            lines.extend([f"print(json.format(bpe.encode({value})))",
                          f"print(json.format(bpe.encode_with(h, {value})))",
                          f"print(bpe.decode(bpe.encode({value})) == {value})"])
            expected.extend([case["ids"], case["ids"], True])
        self.verify(lines, expected)

    def test_pipeline_outputs(self):
        profiles = [(MODEL, "project"), ((FIXTURES / "multilingual.json").resolve(), "normalized")]
        if GPT2:
            profiles.append((GPT2, "gpt2"))
        for path, profile in profiles:
            reference = json.loads((FIXTURES / f"{profile}.json").read_bytes())
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), reference["sha256"])
            lines = [f"print(bpe.load(`{path}`))"]
            expected = [len(json.loads(path.read_bytes())["model"]["vocab"])]
            for case in reference["cases"]:
                raw = case["text"]
                norm = unicodedata.normalize("NFC", raw) if profile == "normalized" else raw
                literal = quoted(raw)
                lines.extend([f"print(json.format(bpe.encode({literal})))",
                              f"print(bpe.decode(bpe.encode({literal})) == {quoted(norm)})",
                              f"print(json.format(bpe.offsets(0, {literal}, true)))",
                              f"print(json.format(bpe.offsets(0, {literal}, false)))"])
                # The only composition in the frozen corpus is a final e with an acute accent.
                # Cover both source scalars when the reference reports the starter.
                original, decoded = [], []
                for start, end in case["offsets"]:
                    full = len(raw) if raw != norm and end == len(norm) else end
                    original.extend([len(raw[:start].encode()), len(raw[:full].encode())])
                    decoded.extend([len(norm[:start].encode()), len(norm[:end].encode())])
                expected.extend([case["ids"], True, original, decoded])
            for pair in reference["pairs"]:
                a, b = quoted(pair["first"]), quoted(pair["second"])
                lines.append(f"print(json.format(bpe.encode_pair(0, {a}, {b})))")
                expected.append(pair["result"])
            if profile == "gpt2":
                lines.extend(["print(json.format(bpe.encode(`x<|endoftext|>y`)))",
                              "print(json.format(bpe.encode_literal(0, `x<|endoftext|>y`)))"])
                expected.extend([[87, 50256, 88], [87, 27, 91, 437, 1659, 5239, 91, 29, 88]])
            with self.subTest(profile=profile):
                self.verify(lines, expected)

    def test_invalid_decodes(self):
        lines = [f"print(bpe.load(`{MODEL}`))"]
        expected = [2048]
        for ids, stage in [("[39,-1]", "decode.ids"), ("[2048]", "decode.ids"),
                           ("[126]", "decode.text"), ("[188]", "decode.text"),
                           ("[126,96]", "")]:
            lines.extend([f"print(json.format(bpe.decode({ids})))", "print(json.format(bpe.last_error()))"])
            expected.extend(["" if stage else "£", stage])
        self.verify(lines, expected)

    def test_handles(self):
        lines = [f"let h = bpe.load_handle(`{MODEL}`)",
                 "print(bpe.close(0))", "print(bpe.close(h))", "print(bpe.close(h))",
                 f"let live = bpe.load_handle(`{MODEL}`)", "print(h != live)",
                 "print(json.format(bpe.encode_with(h, `Hello, PRPL!`)))",
                 "print(json.format(bpe.encode_with(live, `Hello, PRPL!`)))",
                 "print(bpe.close(live))"]
        self.verify(lines, [False, True, False, True, [], REFERENCE["cases"][1]["ids"], True])

    def test_atomic_load(self):
        lines = [f"print(bpe.load(`{MODEL}`))", "let sample = `Hello, PRPL!`",
                 "print(json.format(bpe.encode(sample)))"]
        expected = [2048, REFERENCE["cases"][1]["ids"]]
        for path, stage in models(self.root):
            lines.extend([f"print(bpe.load(`{path}`))", "print(json.format(bpe.last_error()))",
                          "print(bpe.vocab_size())", "print(json.format(bpe.encode(sample)))"])
            expected.extend([-1, stage, 2048, REFERENCE["cases"][1]["ids"]])
        lines.extend([f"print(bpe.load(`{MODEL}`))", "print(json.format(bpe.last_error()))",
                      "print(json.format(bpe.encode(sample)))"])
        expected.extend([2048, "", REFERENCE["cases"][1]["ids"]])
        self.verify(lines, expected)

    def test_fs_tiers(self):
        failed = subprocess.run([CLI, "test", "--vm", "--level", "2",
                                 "tests/language/conformance/cases/tst_tier_guard.prpl"],
                                text=True, capture_output=True, timeout=30)
        self.assertEqual(failed.returncode, 1)
        self.assertIn("E043", failed.stdout + failed.stderr)
        passed = subprocess.run([CLI, "test", "--vm", "examples/bpe_tokenizer/core/bpe_test.prpl"],
                                text=True, capture_output=True, timeout=60)
        self.assertEqual(passed.returncode, 0, passed.stderr)
        self.assertIn("unit 1, integration 1", passed.stdout + passed.stderr)


if __name__ == "__main__":
    unittest.main()
