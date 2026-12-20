#!/usr/bin/env python3
"""Head-to-head BPE tokenizer benchmark:
  1. PRPL BPE (`prpl build --shared` -> libprpl_bpe.so via Python ctypes)
  2. Hugging Face `tokenizers` (Rust BPE with identical vocab/merges)
  3. OpenAI `tiktoken` (`cl100k_base`)
  4. Pure Python BPE (identical vocab/merges)

Run via:
  uv run --with tokenizers --with tiktoken python3 examples/bpe_tokenizer/bench_bpe.py
"""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BPE_DIR = ROOT / "examples" / "bpe_tokenizer"
VOCAB_PATH = BPE_DIR / "vocab.json"
RECEIPT_PATH = ROOT / "benchmarks" / "bpe_tokenizer_receipt.json"

sys.path.insert(0, str(BPE_DIR / "python"))
from prpl_bpe import PrplBpeTokenizer  # noqa: E402


class PurePythonBpe:
    def __init__(self, vocab_path: Path) -> None:
        doc = json.loads(vocab_path.read_text())
        self.vocab: dict[str, int] = doc["vocab"]
        self.ranks: dict[tuple[str, str], int] = {
            tuple(m.split(" ", 1)): i for i, m in enumerate(doc["merges"])
        }
        self.cache: dict[str, list[int]] = {}

    def _bpe_word(self, word: str) -> list[int]:
        hit = self.cache.get(word)
        if hit is not None:
            return hit
        syms = list(word)
        while len(syms) >= 2:
            best_i = -1
            best_r = 10**9
            for i in range(len(syms) - 1):
                r = self.ranks.get((syms[i], syms[i + 1]))
                if r is not None and r < best_r:
                    best_r = r
                    best_i = i
            if best_i < 0:
                break
            syms = syms[:best_i] + [syms[best_i] + syms[best_i + 1]] + syms[best_i + 2 :]
        ids = [self.vocab.get(s, 0) for s in syms]
        self.cache[word] = ids
        return ids

    def encode(self, text: str) -> list[int]:
        out: list[int] = []
        for idx, w in enumerate(text.split(" ")):
            piece = f"_{w}" if idx > 0 else w
            if piece:
                out.extend(self._bpe_word(piece))
        return out


def build_corpus() -> list[str]:
    base = [
        "prpl compiles typed code into fast native binaries with bounded memory",
        "the quick brown fox jumps over the lazy dog while testing bpe merges",
        "observability metrics logs traces and durable workflow execution in production",
        "http router openapi specification and encrypted credential vault under 4mb",
    ]
    return base * 250  # 1,000 lines (~70 KB corpus)


def main() -> int:
    prpl = ROOT / "target" / "debug" / "prpl"
    if not prpl.exists():
        prpl = ROOT / "target" / "release" / "prpl"
    if not prpl.exists():
        print("error: build prpl CLI first", file=sys.stderr)
        return 1

    corpus = build_corpus()
    total_bytes = sum(len(line.encode("utf-8")) for line in corpus)

    with tempfile.TemporaryDirectory() as tmp:
        lib_path = Path(tmp) / "libprpl_bpe.so"
        subprocess.run(
            [
                str(prpl),
                "build",
                "--shared",
                "--optimize",
                str(BPE_DIR / "ffi" / "lib.prpl"),
                "-o",
                str(lib_path),
            ],
            check=True,
        )
        lib_bytes = lib_path.stat().st_size

        # 1. PRPL shared library via Python ctypes
        t0 = time.perf_counter()
        prpl_tok = PrplBpeTokenizer(lib_path, VOCAB_PATH)
        prpl_load_ms = (time.perf_counter() - t0) * 1000.0

        # Verify exact round-trip fidelity
        sample = corpus[0]
        sample_ids = prpl_tok.encode(sample)
        assert prpl_tok.decode(sample_ids) == sample, "PRPL BPE round-trip mismatch"

        # Warmup word cache (matches HF/tiktoken cached word behavior)
        for line in corpus[:8]:
            _ = prpl_tok.encode_count(line)

        t0 = time.perf_counter()
        prpl_tokens = sum(prpl_tok.encode_count(line) for line in corpus)
        prpl_s = time.perf_counter() - t0

    # 2. Pure Python BPE (identical vocab + merges)
    py_tok = PurePythonBpe(VOCAB_PATH)
    for line in corpus[:8]:
        _ = py_tok.encode(line)
    t0 = time.perf_counter()
    py_tokens = sum(len(py_tok.encode(line)) for line in corpus)
    py_s = time.perf_counter() - t0
    assert prpl_tokens == py_tokens, f"token count mismatch: prpl={prpl_tokens} py={py_tokens}"

    results: dict[str, object] = {
        "prpl_ctypes_shared": {
            "shared_lib_bytes": lib_bytes,
            "load_ms": round(prpl_load_ms, 2),
            "tokens": prpl_tokens,
            "elapsed_ms": round(prpl_s * 1000.0, 2),
            "mb_per_sec": round((total_bytes / 1_048_576.0) / prpl_s, 2),
            "tokens_per_sec": round(prpl_tokens / prpl_s, 1),
        },
        "pure_python_bpe": {
            "tokens": py_tokens,
            "elapsed_ms": round(py_s * 1000.0, 2),
            "mb_per_sec": round((total_bytes / 1_048_576.0) / py_s, 2),
            "tokens_per_sec": round(py_tokens / py_s, 1),
        },
    }

    # 3. Hugging Face `tokenizers` (Rust)
    try:
        from tokenizers import Tokenizer
        from tokenizers.models import BPE
        from tokenizers.pre_tokenizers import Whitespace

        doc = json.loads(VOCAB_PATH.read_text())
        hf = Tokenizer(
            BPE(
                vocab=doc["vocab"],
                merges=[tuple(m.split(" ", 1)) for m in doc["merges"]],
                unk_token="<unk>",
            )
        )
        hf.pre_tokenizer = Whitespace()
        for line in corpus[:8]:
            _ = hf.encode(line)
        t0 = time.perf_counter()
        hf_tokens = sum(len(hf.encode(line).ids) for line in corpus)
        hf_s = time.perf_counter() - t0
        results["huggingface_tokenizers"] = {
            "tokens": hf_tokens,
            "elapsed_ms": round(hf_s * 1000.0, 2),
            "mb_per_sec": round((total_bytes / 1_048_576.0) / hf_s, 2),
            "tokens_per_sec": round(hf_tokens / hf_s, 1),
        }
    except Exception as exc:  # noqa: BLE001
        results["huggingface_tokenizers_error"] = str(exc)

    # 4. OpenAI `tiktoken` (Rust)
    try:
        import tiktoken

        enc = tiktoken.get_encoding("cl100k_base")
        for line in corpus[:8]:
            _ = enc.encode(line)
        t0 = time.perf_counter()
        tt_tokens = sum(len(enc.encode(line)) for line in corpus)
        tt_s = time.perf_counter() - t0
        results["openai_tiktoken"] = {
            "tokens": tt_tokens,
            "elapsed_ms": round(tt_s * 1000.0, 2),
            "mb_per_sec": round((total_bytes / 1_048_576.0) / tt_s, 2),
            "tokens_per_sec": round(tt_tokens / tt_s, 1),
        }
    except ImportError:
        pass

    receipt = {
        "benchmark": "bpe_tokenizer_head_to_head",
        "corpus_lines": len(corpus),
        "corpus_bytes": total_bytes,
        "vocab_size": prpl_tok.vocab_size,
        "results": results,
    }
    RECEIPT_PATH.parent.mkdir(parents=True, exist_ok=True)
    RECEIPT_PATH.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
