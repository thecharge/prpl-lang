"""Python ctypes binding for the PRPL BPE tokenizer shared library (`libprpl_bpe.so`)."""

from __future__ import annotations

import ctypes
import json
from pathlib import Path


class PrplBpeTokenizer:
    """Zero-dependency Python wrapper over `prpl build --shared` C ABI."""

    def __init__(self, lib_path: str | Path, vocab_path: str | Path) -> None:
        self._lib = ctypes.CDLL(str(lib_path))
        self._lib.bpe_load.argtypes = [ctypes.c_char_p]
        self._lib.bpe_load.restype = ctypes.c_int64
        self._lib.bpe_vocab_size.argtypes = []
        self._lib.bpe_vocab_size.restype = ctypes.c_int64
        self._lib.bpe_encode_count.argtypes = [ctypes.c_char_p]
        self._lib.bpe_encode_count.restype = ctypes.c_int64
        self._lib.bpe_encode_json.argtypes = [ctypes.c_char_p]
        self._lib.bpe_encode_json.restype = ctypes.c_void_p
        self._lib.bpe_decode_json.argtypes = [ctypes.c_char_p]
        self._lib.bpe_decode_json.restype = ctypes.c_void_p
        self._lib.prpl_free.argtypes = [ctypes.c_void_p]

        loaded = self._lib.bpe_load(str(vocab_path).encode("utf-8"))
        if loaded <= 0:
            raise RuntimeError(f"failed to load BPE vocab from {vocab_path}")
        self.vocab_size = int(loaded)

    def encode_count(self, text: str) -> int:
        return int(self._lib.bpe_encode_count(text.encode("utf-8")))

    def encode(self, text: str) -> list[int]:
        ptr = self._lib.bpe_encode_json(text.encode("utf-8"))
        try:
            raw = ctypes.string_at(ptr).decode("utf-8")
            return json.loads(raw)
        finally:
            self._lib.prpl_free(ptr)

    def decode(self, ids: list[int]) -> str:
        payload = json.dumps(ids, separators=(",", ":")).encode("utf-8")
        ptr = self._lib.bpe_decode_json(payload)
        try:
            return ctypes.string_at(ptr).decode("utf-8")
        finally:
            self._lib.prpl_free(ptr)
