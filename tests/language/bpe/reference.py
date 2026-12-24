"""Independent byte-level token IDs. Run using tokenizers 0.21.4."""

from hashlib import sha256
import json
from pathlib import Path
import sys

import tokenizers
from tokenizers import Tokenizer, decoders, models, normalizers, pre_tokenizers, trainers


ROOT = Path(__file__).resolve().parents[3]
FIXTURES = Path(__file__).resolve().parent
PROJECT = ROOT / "examples/bpe_tokenizer/tokenizer.json"
MODEL = "ce445121a1417ca22b04600198268d19d49cbf202122d87f29d8365c3f250c16"
GPT2 = "8414cab924d8b9b33013f0d221c5862f365ee9be39c5c2bfae8a5a9e970478a6"
CASES = [
    "", "Hello, PRPL!", "fn main() { print(42) }", "price_2 = 19.99",
    "  \t\n\r\n  spaces  ", "we're he'll I'LL can't y'all", "aaaaa ababa aaabaa",
    "café cafe\u0301", "София 日本語 火🔥", "سعر ٣٤", "a" * 511 + "bc" * 70,
    "abc" * 342, "a" * 1025, "  alpha|beta\u001f ", "<|endoftext|> tail",
]
TRAIN = ["София днес", "火と水", "café au lait", "سعر القهوة", "naïve 🚀", "עיר חדשה"]


def multilingual():
    tokenizer = Tokenizer(models.BPE())
    tokenizer.normalizer = normalizers.NFC()
    tokenizer.pre_tokenizer = pre_tokenizers.ByteLevel(add_prefix_space=False, use_regex=False)
    tokenizer.decoder = decoders.ByteLevel()
    trainer = trainers.BpeTrainer(vocab_size=288, min_frequency=2, show_progress=False,
                                  initial_alphabet=pre_tokenizers.ByteLevel.alphabet())
    tokenizer.train_from_iterator(TRAIN * 4, trainer)
    return tokenizer


def snapshot(tokenizer):
    entries = []
    for sample in CASES:
        result = tokenizer.encode(sample, add_special_tokens=False)
        entries.append(dict(text=sample, ids=result.ids, offsets=result.offsets))
    return entries


def verify_or_write(path, text, write):
    if write:
        path.write_text(text, encoding="utf-8")
    elif text != path.read_text(encoding="utf-8"):
        raise ValueError(f"{path.name} differs from the independent tokenizer")


def check(path, digest, name, write):
    blob = path.read_bytes()
    assert sha256(blob).hexdigest() == digest
    tokenizer = Tokenizer.from_str(blob.decode())
    pipeline = sha256(tokenizer.to_str().encode()).hexdigest()
    data = {"sha256": digest, "pipeline": pipeline, "tokenizers": tokenizers.__version__,
            "cases": snapshot(tokenizer)}
    data["pairs"] = []
    for a, b in [("hello<|endoftext|>", "abc"), ("", "cafe\u0301"), ("火", ""), ("", "")]:
        pair = tokenizer.encode(a, b)
        data["pairs"].append({"first": a, "second": b, "result": {
            field: getattr(pair, field) for field in ("ids", "type_ids", "attention_mask", "special_tokens_mask")}})
    verify_or_write(FIXTURES / f"{name}.json", json.dumps(data, ensure_ascii=False) + "\n", write)
    print(name, tokenizer.get_vocab_size(), digest, pipeline)


def main():
    assert tokenizers.__version__ == "0.21.4"
    write = "--write" in sys.argv
    check(PROJECT, MODEL, "project", write)
    tiny = multilingual().to_str()
    verify_or_write(FIXTURES / "multilingual.json", tiny, write)
    check(FIXTURES / "multilingual.json", sha256(tiny.encode()).hexdigest(), "normalized", write)
    if "--gpt2" in sys.argv:
        check(Path(sys.argv[sys.argv.index("--gpt2") + 1]), GPT2, "gpt2", write)


if __name__ == "__main__":
    main()
