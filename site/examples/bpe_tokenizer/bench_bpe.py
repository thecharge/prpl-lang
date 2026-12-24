#!/usr/bin/env python3
"""Compare equal Python outputs for one model. Keep different vocabularies separate."""
from __future__ import annotations

import argparse
import ctypes as c
import glob
import hashlib
import json
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BPE_DIR = ROOT / "examples" / "bpe_tokenizer"
TOKENIZER_PATH = BPE_DIR / "tokenizer.json"
RECEIPT_PATH = ROOT / "benchmarks" / "bpe_tokenizer_receipt.json"

PRETOK_RE = re.compile(
    r" ?[A-Za-z_][A-Za-z0-9_]*| ?[0-9]+| ?[^ \t\n\r\f\vA-Za-z0-9_]+|[ \t\n\r\f\v]+"
)

sys.path.insert(0, str(BPE_DIR / "python"))
from prpl_bpe import PrplBpeTokenizer  # noqa: E402


def bytes_to_unicode() -> dict[int, str]:
    bs = list(range(33, 127)) + list(range(161, 173)) + list(range(174, 256))
    cs = bs[:]
    n = 0
    for b in range(256):
        if b not in bs:
            bs.append(b)
            cs.append(256 + n)
            n += 1
    return {b: chr(c) for b, c in zip(bs, cs)}


class PurePythonByteBpe:
    def __init__(self, tokenizer_path: Path) -> None:
        doc = json.loads(tokenizer_path.read_text(encoding="utf-8"))
        model = doc["model"]
        self.vocab: dict[str, int] = model["vocab"]
        self.ranks: dict[tuple[str, str], int] = {
            (m[0], m[1]) if isinstance(m, list) else tuple(m.split(" ", 1)): i
            for i, m in enumerate(model["merges"])
        }
        self.b2u = bytes_to_unicode()
        self.cache: dict[str, list[int]] = {}

    def _bpe_piece(self, piece: str) -> list[int]:
        mapped = "".join(self.b2u[b] for b in piece.encode("utf-8"))
        hit = self.cache.get(mapped)
        if hit is not None:
            return hit
        syms = list(mapped)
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
        ids = [self.vocab[s] for s in syms]
        self.cache[mapped] = ids
        return ids

    def encode(self, text: str) -> list[int]:
        out: list[int] = []
        for match in PRETOK_RE.finditer(text):
            out.extend(self._bpe_piece(match.group(0)))
        return out


def build_real_corpus() -> list[str]:
    """Build a >= 1 MiB corpus from real PRPL repository docs and source files."""
    files = sorted(
        glob.glob(str(ROOT / "docs" / "guides" / "*.md"))
        + glob.glob(str(ROOT / "examples" / "*" / "*.prpl"))
        + glob.glob(str(ROOT / "examples" / "*" / "*" / "*.prpl"))
    )
    lines: list[str] = []
    for path in files:
        for line in Path(path).read_text(encoding="utf-8", errors="ignore").splitlines(keepends=True):
            if line.strip():
                lines.append(line)
    if not lines:
        raise ValueError("No PRPL corpus found")
    # Repeat real corpus lines until >= 1 MiB
    out: list[str] = []
    total = 0
    while total < 1_048_576:
        for line in lines:
            out.append(line)
            total += len(line.encode("utf-8"))
            if total >= 1_048_576:
                break
    return out


def verify_hf_parity(prpl_tok: PrplBpeTokenizer, hf_tok, real_lines: list[str]) -> dict:
    """Assert 100% exact token-ID array equality & lossless UTF-8 decode against Hugging Face."""
    edge_cases = [
        'fn main() { print("Hello, PRPL! 🚀\\n") }\n',
        "SELECT id, payload FROM durable_events WHERE run_id = '01950a' ORDER BY seq;\n",
        "  indented\tcode  with   spaces & symbols: <= >= != -> {}\n",
        "UTF-8 multilingual: café naïve résumé 日本語 Кириллица 🔥✨",
        '{"jsonrpc":"2.0","method":"session/message","params":{"tokens":[1,2,3]}}',
        "   \t\n\r\n   ",
        "a",
        "",
    ]
    samples = edge_cases + real_lines[:100]
    for idx, sample in enumerate(samples):
        prpl_ids = prpl_tok.encode(sample)
        hf_ids = hf_tok.encode(sample).ids
        if prpl_ids != hf_ids:
            raise AssertionError(
                f"Token ID mismatch on sample #{idx}: {sample!r}\n"
                f"  PRPL: {prpl_ids[:20]}\n  HF:   {hf_ids[:20]}"
            )
        decoded = prpl_tok.decode(prpl_ids)
        if decoded != sample:
            raise AssertionError(f"Round-trip decode mismatch on sample #{idx}: {sample!r} != {decoded!r}")
    return {"checked_samples": len(samples), "exact_token_id_match_pct": 100.0, "unk_drops": 0}


def measure_boundary(tok, rows, expected):
    """Time one warm call, including native output allocation, and its foreign conversions."""
    start = time.perf_counter_ns()
    encoded = [row.encode("utf-8") for row in rows]
    payload = b"".join(encoded)
    offsets = (c.c_uint64 * (len(rows) + 1))()
    ends = (c.c_uint64 * (len(rows) + 1))()
    for i, row in enumerate(encoded):
        offsets[i + 1] = offsets[i] + len(row)
    result = c.c_void_p()
    packed = time.perf_counter_ns()
    status = tok._batch(tok._handle, payload, len(payload), offsets, len(rows), c.byref(result), ends)
    called = time.perf_counter_ns()
    if status:
        raise ValueError(f"Native batch status {status}")
    try:
        ids = c.cast(result, c.POINTER(c.c_int32))
        out = [ids[ends[i]:ends[i + 1]] for i in range(len(rows))]
    finally:
        tok._free(result)
    converted = time.perf_counter_ns()
    assert out == expected
    return {"pack_ms": (packed-start)/1e6, "native_call_ms": (called-packed)/1e6,
            "to_python_and_free_ms": (converted-called)/1e6}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipt", type=Path, default=RECEIPT_PATH)
    parser.add_argument("--tiktoken", action="store_true", help="Time a different vocabulary separately")
    args = parser.parse_args()
    prpl = ROOT / "target" / "debug" / "prpl"
    if not prpl.exists():
        prpl = ROOT / "target" / "release" / "prpl"
    if not prpl.exists():
        print("error: build prpl CLI first", file=sys.stderr)
        return 1

    from tokenizers import Tokenizer  # type: ignore[import-untyped]


    corpus = build_real_corpus()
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

        # 1. Load PRPL shared library & Hugging Face on the EXACT SAME tokenizer.json
        t0 = time.perf_counter()
        prpl_tok = PrplBpeTokenizer(lib_path, TOKENIZER_PATH)
        prpl_load_ms = (time.perf_counter() - t0) * 1000.0

        t0 = time.perf_counter()
        hf_tok = Tokenizer.from_file(str(TOKENIZER_PATH))
        hf_load_ms = (time.perf_counter() - t0) * 1000.0

        t0 = time.perf_counter()
        first = prpl_tok.encode_batch(corpus)
        cold_s = time.perf_counter() - t0
        t0 = time.perf_counter()
        hf_first = [enc.ids for enc in hf_tok.encode_batch(corpus)]
        hf_cold_s = time.perf_counter() - t0
        assert first == hf_first
        train_text = "ab cd ef gh ab cd ef gh\nhello 123 hello 123 café\n" * 4
        t0 = time.perf_counter()
        trained = prpl_tok.train(train_text, 282)
        training_s = time.perf_counter() - t0
        parity = verify_hf_parity(prpl_tok, hf_tok, corpus)

        # Warmup all tokenizers on first 64 lines
        warm = corpus[:64]
        _ = prpl_tok.encode_batch(warm)
        _ = hf_tok.encode_batch(warm)

        # Benchmark PRPL encode_batch (materialized list[list[int]], apples-to-apples)
        t0 = time.perf_counter()
        prpl_batch_ids = prpl_tok.encode_batch(corpus)
        prpl_batch_s = time.perf_counter() - t0
        prpl_tokens = sum(len(ids) for ids in prpl_batch_ids)

        # Benchmark PRPL native int32 array (zero-copy flat buffer for NumPy/PyTorch/C)
        t0 = time.perf_counter()
        prpl_flat = prpl_tok.encode_batch_flat(corpus)
        prpl_flat_s = time.perf_counter() - t0
        assert len(prpl_flat) == prpl_tokens + len(corpus) - 1

        # Benchmark PRPL decode on first 500 lines
        t0 = time.perf_counter()
        decoded_check = [prpl_tok.decode(ids) for ids in prpl_batch_ids[:500]]
        prpl_decode_s = time.perf_counter() - t0
        assert decoded_check == corpus[:500], "PRPL batch decode mismatch"

        # Benchmark Hugging Face encode_batch -> materialized list[list[int]] (IDENTICAL tokenizer.json)
        t0 = time.perf_counter()
        hf_batch_ids = [enc.ids for enc in hf_tok.encode_batch(corpus)]
        hf_batch_s = time.perf_counter() - t0
        hf_tokens = sum(len(ids) for ids in hf_batch_ids)
        assert prpl_batch_ids == hf_batch_ids, "FULL 1 MiB corpus token-ID mismatch between PRPL and HF!"

        assert first == prpl_batch_ids
        split = measure_boundary(prpl_tok, corpus, hf_batch_ids)
        prpl_tok.close()
        other = {}
        if args.tiktoken:
            import tiktoken
            tt_enc = tiktoken.get_encoding("cl100k_base")
            tt_enc.encode_batch(warm)
            t0 = time.perf_counter()
            tt_batch = tt_enc.encode_batch(corpus)
            other["cl100k_base"] = {"elapsed_ms": (time.perf_counter() - t0) * 1000,
                                    "tokens": sum(map(len, tt_batch))}

        # Benchmark Pure Python Byte-Level BPE (IDENTICAL tokenizer.json)
        py_tok = PurePythonByteBpe(TOKENIZER_PATH)
        for line in warm:
            _ = py_tok.encode(line)
        t0 = time.perf_counter()
        py_batch = [py_tok.encode(line) for line in corpus]
        py_batch_s = time.perf_counter() - t0
        py_tokens = sum(len(ids) for ids in py_batch)
        assert py_batch == hf_batch_ids, f"pure python mismatch: {py_tokens} vs {hf_tokens}"

    results = {
        "prpl_ctypes_shared": {
            "shared_lib_bytes": lib_bytes,
            "load_ms": round(prpl_load_ms, 2),
            "tokens": prpl_tokens,
            "first_batch_ms": cold_s * 1000,
            "warm_boundary": split,
            "training_ms": training_s * 1000,
            "training_bytes": len(train_text.encode()),
            "training_vocab": len(trained["model"]["vocab"]),
            "elapsed_ms": round(prpl_batch_s * 1000.0, 2),
            "mb_per_sec": round((total_bytes / 1_048_576.0) / prpl_batch_s, 2),
            "tokens_per_sec": round(prpl_tokens / prpl_batch_s, 1),
            "flat_int32_elapsed_ms": round(prpl_flat_s * 1000.0, 2),
            "flat_int32_mb_per_sec": round((total_bytes / 1_048_576.0) / prpl_flat_s, 2),
            "decode_500_lines_ms": round(prpl_decode_s * 1000.0, 2),
        },
        "huggingface_tokenizers": {
            "load_ms": round(hf_load_ms, 2),
            "tokens": hf_tokens,
            "first_batch_ms": hf_cold_s * 1000,
            "elapsed_ms": round(hf_batch_s * 1000.0, 2),
            "mb_per_sec": round((total_bytes / 1_048_576.0) / hf_batch_s, 2),
            "tokens_per_sec": round(hf_tokens / hf_batch_s, 1),
        },
        "pure_python_bpe": {
            "tokens": py_tokens,
            "elapsed_ms": round(py_batch_s * 1000.0, 2),
            "mb_per_sec": round((total_bytes / 1_048_576.0) / py_batch_s, 2),
            "tokens_per_sec": round(py_tokens / py_batch_s, 1),
        },
    }

    receipt = {
        "benchmark": "bpe_tokenizer_head_to_head",
        "tokenizer_format": "huggingface_byte_level_bpe_v1",
        "corpus_source": "real_repo_docs_and_prpl_sources",
        "corpus_lines": len(corpus),
        "corpus_bytes": total_bytes,
        "vocab_size": prpl_tok.vocab_size,
        "hf_parity": parity,
        "results": results,
        "other_vocabularies": other,
        "corpus_sha256": hashlib.sha256("".join(corpus).encode()).hexdigest(),
        "model_sha256": hashlib.sha256(TOKENIZER_PATH.read_bytes()).hexdigest(),
        "batch_output": "list[list[int]]",
        "throughput_unit": "MiB/s",
    }
    args.receipt.parent.mkdir(parents=True, exist_ok=True)
    args.receipt.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
