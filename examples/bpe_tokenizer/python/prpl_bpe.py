"""Python ctypes binding for the PRPL Byte-Level BPE tokenizer (`libprpl_bpe.so`)."""

from __future__ import annotations

import array
import ctypes
import json
from pathlib import Path

_BATCH_SEP = "\x1f"


class PrplBpeTokenizer:
    """Zero-dependency Python wrapper over `prpl build --shared` native int32 C ABI."""

    def __init__(self, lib_path: str | Path, vocab_path: str | Path) -> None:
        self._lib = ctypes.CDLL(str(lib_path))
        self._lib.bpe_load.argtypes = [ctypes.c_char_p]
        self._lib.bpe_load.restype = ctypes.c_int64
        self._lib.bpe_vocab_size.argtypes = []
        self._lib.bpe_vocab_size.restype = ctypes.c_int64
        self._lib.bpe_encode.argtypes = [ctypes.c_char_p, ctypes.POINTER(ctypes.POINTER(ctypes.c_int32))]
        self._lib.bpe_encode.restype = ctypes.c_int64
        self._lib.bpe_encode_batch_flat.argtypes = [
            ctypes.c_char_p,
            ctypes.c_char_p,
            ctypes.POINTER(ctypes.POINTER(ctypes.c_int32)),
        ]
        self._lib.bpe_encode_batch_flat.restype = ctypes.c_int64
        self._lib.bpe_decode_json.argtypes = [ctypes.c_char_p]
        self._lib.bpe_decode_json.restype = ctypes.c_void_p
        self._lib.bpe_train_json.argtypes = [ctypes.c_char_p, ctypes.c_int64]
        self._lib.bpe_train_json.restype = ctypes.c_void_p
        self._lib.prpl_free.argtypes = [ctypes.c_void_p]

        loaded = self._lib.bpe_load(str(vocab_path).encode("utf-8"))
        if loaded <= 0:
            raise RuntimeError(f"failed to load BPE vocab from {vocab_path}")
        self.vocab_size = int(loaded)

    def encode(self, text: str) -> list[int]:
        out_ptr = ctypes.POINTER(ctypes.c_int32)()
        n = int(self._lib.bpe_encode(text.encode("utf-8"), ctypes.byref(out_ptr)))
        if n <= 0 or not out_ptr:
            return []
        try:
            arr = array.array("i")
            arr.frombytes(ctypes.string_at(out_ptr, n * 4))
            return arr.tolist()
        finally:
            self._lib.prpl_free(out_ptr)

    def encode_batch_flat(self, texts: list[str]) -> array.array:
        """Encode a batch into a contiguous native int32 array (-1 delimits lines)."""
        joined = _BATCH_SEP.join(texts).encode("utf-8")
        out_ptr = ctypes.POINTER(ctypes.c_int32)()
        n = int(
            self._lib.bpe_encode_batch_flat(
                joined, _BATCH_SEP.encode("utf-8"), ctypes.byref(out_ptr)
            )
        )
        if n <= 0 or not out_ptr:
            return array.array("i")
        try:
            arr = array.array("i")
            arr.frombytes(ctypes.string_at(out_ptr, n * 4))
            return arr
        finally:
            self._lib.prpl_free(out_ptr)

    def encode_batch(self, texts: list[str]) -> list[list[int]]:
        """Encode a batch of strings into exact per-line lists of integer token IDs."""
        if not texts:
            return []
        flat = self.encode_batch_flat(texts).tolist()
        out: list[list[int]] = []
        start = 0
        for i, tok in enumerate(flat):
            if tok == -1:
                out.append(flat[start:i])
                start = i + 1
        out.append(flat[start:])
        return out

    def decode(self, ids: list[int]) -> str:
        payload = json.dumps(ids, separators=(",", ":")).encode("utf-8")
        ptr = self._lib.bpe_decode_json(payload)
        try:
            return ctypes.string_at(ptr).decode("utf-8")
        finally:
            self._lib.prpl_free(ptr)

    def train(self, corpus: str, target_vocab_size: int = 300) -> dict:
        ptr = self._lib.bpe_train_json(corpus.encode("utf-8"), int(target_vocab_size))
        try:
            raw = ctypes.string_at(ptr).decode("utf-8")
            return json.loads(raw)
        finally:
            self._lib.prpl_free(ptr)
