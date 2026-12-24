"""Handle-scoped bindings for the PRPL byte-level tokenizer."""

from __future__ import annotations

import array
import ctypes as c
import json
from pathlib import Path
from threading import RLock
import weakref


_U64 = c.c_uint64
_I64 = c.c_int64
_ID = c.c_int32
_POINTER = c.c_void_p


def _bind(lib, name, result, *parameters):
    fn = getattr(lib, name)
    fn.argtypes = list(parameters)
    fn.restype = result
    return fn


def _check(status):
    if status == 6:
        raise RuntimeError("The tokenizer is closed")
    if status:
        raise ValueError(f"PRPL tokenizer status {status}")


class PrplBpeTokenizer:
    """Hold an independent model. Use a with block to release the slot promptly."""

    def __init__(self, lib_path: str | Path, vocab_path: str | Path) -> None:
        self._lock = RLock()
        lib = c.CDLL(str(Path(lib_path).resolve()))
        self._open = _bind(lib, "prpl_bpe_open_v1", _I64, c.c_char_p, c.POINTER(_U64))
        self._close = _bind(lib, "prpl_bpe_close_v1", c.c_uint32, _I64)
        self._scan = _bind(lib, "prpl_bpe_scan_v1", c.c_uint32, _I64, c.c_char_p, _U64,
                           c.c_uint32, c.POINTER(_U64), c.POINTER(_POINTER), c.POINTER(_U64))
        self._batch = _bind(lib, "prpl_bpe_batch_v1", c.c_uint32, _I64, c.c_char_p, _U64,
                            c.POINTER(_U64), _U64, c.POINTER(_POINTER), c.POINTER(_U64))
        self._bytes = _bind(lib, "prpl_bpe_bytes_v1", c.c_uint32, _I64, c.POINTER(_ID),
                            _U64, c.POINTER(_POINTER), c.POINTER(_U64))
        self._train = _bind(lib, "bpe_train_json", _POINTER, c.c_char_p, _I64)
        self._free = _bind(lib, "prpl_free", None, _POINTER)
        self._release = None
        self.reload(vocab_path)

    def reload(self, path: str | Path) -> None:
        """Publish the new handle only after the whole model loads."""
        with self._lock:
            size = _U64()
            filename = bytes(Path(path))
            if b"\x00" in filename:
                raise ValueError("The model path contains a zero byte")
            handle = self._open(filename, c.byref(size))
            if handle <= 0:
                raise ValueError(f"Failed to load BPE model from {path}")
            previous = self._release
            self._handle = handle
            self._release = weakref.finalize(self, self._close, handle)
            self.vocab_size = size.value
            if previous:
                previous()

    def close(self) -> None:
        with self._lock:
            self._release()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def _prefix(self, handle, pending, final):
        used, count, ptr = _U64(), _U64(), _POINTER()
        status = self._scan(handle, bytes(pending), len(pending), final,
                            c.byref(used), c.byref(ptr), c.byref(count))
        if status == 3:
            raise BufferError("No safe token boundary in 65536 pending bytes")
        _check(status)
        try:
            result = array.array("i")
            if ptr:
                result.frombytes(c.string_at(ptr, 3 * count.value * c.sizeof(_ID)))
            return used.value, result
        finally:
            if ptr:
                self._free(ptr)

    def encode_stream(self, chunks):
        """Yield (id, byte start, byte end). Reject an unresolved prefix over 64 KiB."""
        with self._lock:
            handle = self._handle
        pending = bytearray()
        base = 0
        for chunk in chunks:
            view = memoryview(chunk).cast("B")
            while view:
                take = min(65536 - len(pending), len(view))
                pending.extend(view[:take])
                view = view[take:]
                if view or (len(pending) >= 4096 and 10 in pending and len(pending) < 65536):
                    used, triples = self._prefix(handle, pending, False)
                    for i in range(0, len(triples), 3):
                        yield triples[i], base + triples[i+1], base + triples[i+2]
                    del pending[:used]
                    base += used
        _, triples = self._prefix(handle, pending, True)
        for i in range(0, len(triples), 3):
            yield triples[i], base + triples[i+1], base + triples[i+2]

    def encode_bytes(self, data: bytes) -> list[int]:
        return self._rows([data])[0].tolist()

    def encode(self, text: str) -> list[int]:
        return self.encode_bytes(text.encode("utf-8"))

    def _rows(self, rows: list[bytes]) -> tuple[array.array, list[int]]:
        offsets = (_U64 * (len(rows) + 1))()
        ends = (_U64 * (len(rows) + 1))()
        for i, row in enumerate(rows):
            offsets[i + 1] = offsets[i] + len(row)
        payload = b"".join(rows)
        ptr = _POINTER()
        with self._lock:
            _check(self._batch(self._handle, payload, len(payload), offsets, len(rows), c.byref(ptr), ends))
        try:
            result = array.array("i")
            if ptr:
                result.frombytes(c.string_at(ptr, ends[-1] * c.sizeof(_ID)))
            return result, list(ends)
        finally:
            if ptr:
                self._free(ptr)

    def encode_batch_offsets(self, texts: list[str]) -> tuple[array.array, list[int]]:
        """Return packed IDs and one more offset than there are input strings."""
        return self._rows([text.encode("utf-8") for text in texts])

    def encode_batch_flat(self, texts: list[str]) -> array.array:
        """Keep the original flat result format for callers expecting -1 boundaries."""
        ids, offsets = self.encode_batch_offsets(texts)
        flat = array.array("i")
        for i, end in enumerate(offsets[1:]):
            if i:
                flat.append(-1)
            flat.extend(ids[offsets[i]:end])
        return flat

    def encode_batch(self, texts: list[str]) -> list[list[int]]:
        ids, offsets = self.encode_batch_offsets(texts)
        return [ids[offsets[i]:end].tolist() for i, end in enumerate(offsets[1:])]

    def decode_bytes(self, ids: list[int]) -> bytes:
        if any(type(token) is not int or not 0 <= token < 2**31 for token in ids):
            raise ValueError("Expected nonnegative signed 32-bit token IDs")
        values = (_ID * len(ids))(*ids)
        ptr = _POINTER()
        size = _U64()
        with self._lock:
            _check(self._bytes(self._handle, values, len(ids), c.byref(ptr), c.byref(size)))
        try:
            return c.string_at(ptr, size.value) if ptr else b""
        finally:
            if ptr:
                self._free(ptr)

    def decode(self, ids: list[int]) -> str:
        return self.decode_bytes(ids).decode("utf-8")

    def train(self, corpus: str, target_vocab_size: int = 300) -> dict:
        if type(target_vocab_size) is not int or not 256 <= target_vocab_size <= 2**20:
            raise ValueError("Expected a vocabulary size between 256 and 1048576")
        if "\x00" in corpus:
            raise ValueError("The text trainer cannot represent an embedded zero byte")
        with self._lock:
            ptr = self._train(corpus.encode("utf-8"), target_vocab_size)
        if not ptr:
            raise RuntimeError("PRPL training failed")
        try:
            return json.loads(c.string_at(ptr))
        finally:
            self._free(ptr)
