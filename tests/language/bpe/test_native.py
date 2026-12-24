"""Exercise the actual shared library through the example binding."""

from concurrent.futures import ThreadPoolExecutor
import ctypes as c
import hashlib
import http.client
import json
from pathlib import Path
import random
import re
import socket
import subprocess
import sys
import tempfile
import time
import unittest
import unicodedata
from unittest.mock import patch

from tokenizers import Tokenizer

EXAMPLE = Path("examples/bpe_tokenizer")
sys.path.insert(0, str(EXAMPLE / "python"))
from prpl_bpe import PrplBpeTokenizer  # noqa: E402

LIB = Path(sys.argv.pop(1)).resolve()
MODEL = EXAMPLE / "tokenizer.json"


def rss_kib():
    for line in Path("/proc/self/status").read_text().splitlines():
        if line.startswith("VmRSS:"):
            return int(line.split()[1])
    raise AssertionError("Linux did not report VmRSS")


class Native(unittest.TestCase):
    def test_published_example(self):
        guide = (Path(__file__).resolve().parents[3] / "docs/guides/ffi-and-interop.md").read_text()
        section = guide.split("## Train and replace")[1]
        instructions, = re.findall(r"^```bash\n(.*?)^```$", section, re.S | re.M)
        self.assertEqual(instructions.splitlines(), ["mkdir -p target/tokenizer-demo",
            "prpl build --shared --level 2 examples/bpe_tokenizer/ffi/lib.prpl -o target/tokenizer-demo/libprpl_bpe.so"])
        code, = re.findall(r"^```python\n(.*?)^```$", section, re.S | re.M)
        result = subprocess.check_output([sys.executable, "-B", "-c", code], text=True, timeout=30)
        self.assertEqual(result.splitlines(), ["[39, 1104, 296, 11, 984, 0]", "Hello, PRPL!",
                         "275 ['hello café', '', 'ghab', 'Здравей']"])

    def setUp(self):
        self.tok = PrplBpeTokenizer(LIB, MODEL)
        self.addCleanup(self.tok.close)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "tokenizer.json"

    def test_bytes(self):
        vocab = json.loads(MODEL.read_bytes())["model"]["vocab"]
        direct = {*range(33, 127), *range(161, 173), *range(174, 256)}
        extra = sorted(set(range(256)) - direct)
        for i in range(256):
            token = vocab[chr(i if i in direct else 256 + extra.index(i))]
            self.assertEqual(self.tok.encode_bytes(bytes([i])), [token])
            self.assertEqual(self.tok.decode_bytes([token]), bytes([i]))
        for fragment in [b"\xf0", b"\xf0\x9f", b"\xf0\x9f\x94"]:
            ids = self.tok.encode_bytes(fragment)
            self.assertEqual(self.tok.decode_bytes(ids), fragment)
            with self.assertRaises(UnicodeDecodeError):
                self.tok.decode(ids)
        for bad in [-1, 2048, 2**32, 0.1, True]:
            with self.assertRaises(ValueError):
                self.tok.decode([bad])
        rng = random.Random(802)
        for i in range(500):
            data = rng.randbytes(i * 3)
            self.assertEqual(self.tok.decode_bytes(self.tok.encode_bytes(data)), data)

    def test_offsets(self):
        rows = ["", "a\x00b", "💡", "\x1f", "", "", "Здравей", ""]
        expected = [self.tok.encode(row) for row in rows]
        self.assertEqual(self.tok.encode_batch(rows), expected)
        self.assertEqual(self.tok.encode_batch([]), [])
        self.assertEqual(self.tok.encode_batch(["", ""]), [[], []])
        packed, offsets = self.tok.encode_batch_offsets(rows)
        self.assertEqual(offsets, [sum(map(len, expected[:i])) for i in range(len(rows) + 1)])
        self.assertEqual(list(packed), sum(expected, []))
        for bad in [(1, 1, 2), (0, 3, 2), (0, 1, 1)]:
            out = c.c_void_p()
            buf = c.c_uint64 * 3
            status = self.tok._batch(self.tok._handle, b"ab", 2, buf(*bad), 2, c.byref(out), buf())
            self.assertNotEqual(status, 0)
            self.assertFalse(out)

    def test_normalization(self):
        fixture = Path(__file__).resolve().with_name("multilingual.json")
        self.tok.reload(fixture)
        independent = Tokenizer.from_file(str(fixture))
        samples = ["a\u0315\u0300", "\u1100\u1161\u11a8", "\u0344", "\u212b", "가", "Å", "🏳️‍🌈"]
        samples.extend(chr(i) for i in range(0x110000) if unicodedata.decomposition(chr(i))
                       and not unicodedata.decomposition(chr(i)).startswith("<"))
        for sample in samples:
            ids = self.tok.encode(sample)
            self.assertEqual(ids, independent.encode(sample).ids)
            self.assertEqual(self.tok.decode(ids), unicodedata.normalize("NFC", sample))

    def test_stream(self):
        fixture = Path(__file__).resolve().with_name("multilingual.json")
        data = "السعر ٣٤\ncafe\u0301\nhello 火🔥 София\n끝".encode()
        for model in [MODEL, fixture]:
            self.tok.reload(model)
            reference = Tokenizer.from_file(str(model)).encode(data.decode())
            expected = list(self.tok.encode_stream([data]))
            self.assertEqual([item[0] for item in expected], reference.ids)
            self.assertEqual(expected[-1][2], len(data))
            for i in range(len(data) + 1):
                self.assertEqual(list(self.tok.encode_stream([data[:i], b"", data[i:]])), expected)
            self.assertEqual(list(self.tok.encode_stream(bytes([x]) for x in data)), expected)
            with self.assertRaises(ValueError):
                list(self.tok.encode_stream([data, b"\xf0"]))
            self.assertEqual(list(self.tok.encode_stream([])), [])

    def test_stream_bound(self):
        row = b"abc" * 21000 + b"\n"
        tokenized = list(self.tok.encode_stream([row]))
        self.assertEqual([x[0] for x in tokenized], self.tok.encode_bytes(row))
        self.assertEqual(tokenized[-1][2], len(row))
        combined = row * 4
        chunks = (combined[i:i+4093] for i in range(0, len(combined), 4093))
        for index, (token, start, end) in enumerate(self.tok.encode_stream(chunks)):
            part, pos = divmod(index, len(tokenized))
            ident, a, b = tokenized[pos]
            self.assertEqual((token, start, end), (ident, a + part * len(row), b + part * len(row)))
        self.assertEqual(index + 1, len(tokenized) * 4)
        with self.assertRaises(BufferError):
            list(self.tok.encode_stream([b"x" * 65537]))
        self.assertEqual(len(list(self.tok.encode_stream([b"x" * 65536]))), len(self.tok.encode("x" * 65536)))
        self.assertEqual(list(self.tok.encode_stream([b"a"])), [(64, 0, 1)])
        def reloading():
            yield b"abc"
            self.tok.reload(MODEL)
            yield b"def"
        with self.assertRaises(RuntimeError):
            list(self.tok.encode_stream(reloading()))

    def test_free_on_success_and_error(self):
        with patch.object(self.tok, "_free", wraps=self.tok._free) as release:
            self.tok.decode(self.tok.encode("abc"))
            self.assertEqual(release.call_count, 2)
            with patch("prpl_bpe.c.string_at", side_effect=MemoryError):
                with self.assertRaises(MemoryError):
                    self.tok.encode_batch(["abc"])
                with self.assertRaises(MemoryError):
                    self.tok.decode([0])
                with self.assertRaises(MemoryError):
                    self.tok.train("abab", 258)
            self.assertEqual(release.call_count, 5)
            self.tok.decode([])
            self.tok.encode_batch([])
            self.assertEqual(release.call_count, 5)

    def test_independent_models(self):
        doc = json.loads(MODEL.read_bytes())
        vocab = doc["model"]["vocab"]
        vocab["a"], vocab["b"] = vocab["b"], vocab["a"]
        self.path.write_text(json.dumps(doc, ensure_ascii=False))

        def work(tok, letter):
            expected = [[vocab[letter]], [], [vocab[letter]]]
            for _ in range(1000):
                self.assertEqual(tok.encode_batch(["a", "", "a"]), expected)

        with PrplBpeTokenizer(LIB, self.path) as other, ThreadPoolExecutor(2) as pool:
            jobs = [pool.submit(work, self.tok, "b"), pool.submit(work, other, "a")]
            for job in jobs:
                job.result()
        with self.assertRaises(ValueError):
            self.tok.reload(str(MODEL) + "\x00unknown")
        with self.assertRaises(ValueError):
            self.tok.reload(self.path.parent / "missing")
        self.assertEqual(self.tok.encode("a"), [vocab["b"]])
        self.tok.close()
        self.tok.close()
        with self.assertRaises(RuntimeError):
            self.tok.encode("a")

    def test_service(self):
        trained = self.tok.train("ab cd ef gh ab cd ef gh\nhello 123 hello 123 café\n" * 4, 282)
        self.path.write_text(json.dumps(trained, ensure_ascii=False))
        independent = Tokenizer.from_file(str(self.path))
        binary = LIB.with_name("serve-bpe")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        with subprocess.Popen([binary, self.path, str(port)]) as process:
            try:
                for _ in range(250):
                    self.assertIsNone(process.poll())
                    try:
                        with socket.create_connection(("127.0.0.1", port), timeout=1):
                            break
                    except ConnectionRefusedError:
                        time.sleep(0.02)
                for row in ["hello café", "", "Здравей", 23, "a" * 4097, "hello 123"]:
                    client = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                    try:
                        body = json.dumps({"content": row}, ensure_ascii=False).encode()
                        client.request("POST", "/encode", body, {"Content-Type": "application/json"})
                        response = client.getresponse()
                        data = response.read()
                        if not isinstance(row, str) or len(row) > 4096:
                            self.assertEqual(response.status, 400, data[:100])
                        else:
                            self.assertEqual(response.status, 200, data[:100])
                            self.assertEqual(json.loads(data), {"ids": independent.encode(row).ids,
                                                               "vocab_size": independent.get_vocab_size()})
                    finally:
                        client.close()
            finally:
                process.terminate()
                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    process.kill()

    def test_training(self):
        corpus = "ab cd ef gh ab cd ef gh\nhello 123 hello 123 café\n" * 4
        def train():
            return json.dumps(self.tok.train(corpus, 282), ensure_ascii=False, separators=(",", ":"))
        first = train()
        for _ in range(4):
            self.assertEqual(train(), first)
        self.path.write_text(first)
        independent = Tokenizer.from_file(str(self.path))
        self.tok.reload(self.path)
        self.assertGreater(self.tok.vocab_size, 256)
        print("Trained", self.tok.vocab_size, hashlib.sha256(first.encode()).hexdigest())
        rows = ["hello café", "123cd gh", "ghab\n\t hello!", "f😀e", "Здравей", "  ab ef"]
        self.assertEqual(self.tok.encode_batch(rows), [independent.encode(row).ids for row in rows])

    @unittest.skipUnless(sys.platform == "linux", "Linux RSS measurement")
    def test_steady_state(self):
        samples = []
        for cycle in range(13):
            self.tok.reload(MODEL)
            for batch in range(40):
                rows = [f"word{cycle}_{batch}_{i:0128d}" for i in range(100)]
                ids = self.tok.encode_batch(rows)
                self.assertEqual(self.tok.decode(ids[-1]), rows[-1])
            samples.append(rss_kib())
        print("Warmup and ten reloads (KiB)", samples)
        self.assertLess(max(samples[3:]) - min(samples[3:]), 8192)


if __name__ == "__main__":
    unittest.main()
