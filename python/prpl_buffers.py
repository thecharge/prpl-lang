"""One-dimensional CPU buffers from a library built by prpl build --shared."""

import ctypes as c
import itertools
from pathlib import Path
import weakref

import numpy as np

if __package__:
    from . import prpl_interop_messages as messages
else:
    import prpl_interop_messages as messages


class Layout(c.Structure):
    _fields_ = [
        ("version", c.c_uint32), ("kind", c.c_uint32), ("flags", c.c_uint32),
        ("reserved", c.c_uint32), ("bytes", c.c_uint64), ("offset", c.c_uint64),
        ("count", c.c_uint64), ("stride", c.c_int64), ("base", c.c_void_p),
    ]


class Handle(c.Structure):
    _fields_ = [("layout", Layout), ("owner", c.c_void_p)]


_PINS = {}
_IDS = itertools.count(1)
_DROP = c.CFUNCTYPE(None, c.c_void_p)
_TYPES = {1: np.dtype("int64"), 2: np.dtype("float64"), 3: np.dtype("uint8"),
          4: np.dtype("uint8"), 5: np.dtype("int32")}


@_DROP
def _release(key):
    _PINS.pop(key, None)


def _check(status):
    if status == 4:
        raise BufferError(messages.BUFFER_COPY)
    if status not in (0, 1):
        raise BufferError(messages.BUFFER_STATUS.format(status))
    return status == 1


def _describe(array):
    kind = next((k for k, dtype in _TYPES.items() if dtype == array.dtype), None)
    if not kind or array.ndim != 1:
        raise BufferError(messages.BUFFER_LAYOUT)
    stride = array.strides[0] if array.size > 1 else array.itemsize
    span = (array.size - 1) * stride if array.size else 0
    size = abs(span) + array.itemsize if array.size else 0
    offset = max(-span, 0)
    return Layout(1, kind, int(not array.flags.writeable), 0, size, offset,
                  array.size, stride, array.ctypes.data - offset)


class Library:
    def __init__(self, path):
        self.native = c.CDLL(str(Path(path).resolve()))
        handle = c.POINTER(Handle)
        self._import = self._bind("prpl_buffer_import_v1", c.POINTER(Layout),
                                  c.c_void_p, _DROP, c.c_uint32, handle)
        self._clone = self._bind("prpl_buffer_clone_v1", handle, handle)
        self._release = self._bind("prpl_buffer_release_v1", handle)

    def _bind(self, name, *types):
        operation = getattr(self.native, name)
        operation.argtypes = types
        operation.restype = c.c_uint32
        return operation

    def borrow(self, source, *, copy=None):
        """Keep the original buffer alive. Set copy=False to forbid a layout repair."""
        array = np.asarray(memoryview(source))
        layout = _describe(array)
        key = next(_IDS)
        out = Handle()
        _PINS[key] = array
        try:
            policy = 1 if copy is None else (2 if copy else 0)
            copied = _check(self._import(layout, key, _release, policy, out))
        finally:
            if not out.owner or out.layout.base != layout.base or copy is True:
                _PINS.pop(key, None)
        return Buffer(self, out, copied)

    def from_dlpack(self, source, *, copy=False):
        if source.__dlpack_device__() != (1, 0):
            raise BufferError(messages.CPU_ONLY)
        view = np.from_dlpack(source, copy=False)
        return self.borrow(view, copy=copy)

    def transform(self, name, buffer):
        """Call a checked PRPL int[] -> int[] export. Lists materialize on each side."""
        handle = c.POINTER(Handle)
        operation = self._bind("prpl_v1_" + name, handle, handle)
        out = Handle()
        copied = _check(operation(buffer.live(), out))
        return Buffer(self, out, copied)


class Buffer:
    def __init__(self, library, handle, copied):
        self.library = library
        self._handle = handle
        self.copied = copied
        self.close = weakref.finalize(self, library._release, handle)

    def live(self):
        if not self._handle.owner:
            raise BufferError(messages.BUFFER_CLOSED)
        return self._handle

    def numpy(self):
        """Pin an independent handle for the entire lifetime of this read-only view."""
        clone = Handle()
        _check(self.library._clone(self.live(), clone))
        layout = clone.layout
        raw = (c.c_uint8 * layout.bytes).from_address(layout.base or 0)
        weakref.finalize(raw, self.library._release, clone)
        dtype = _TYPES[layout.kind]
        flat = np.frombuffer(memoryview(raw).toreadonly(), dtype=dtype,
                             count=layout.bytes // dtype.itemsize)
        return flat[layout.offset // dtype.itemsize::layout.stride // dtype.itemsize][:layout.count]

    def tensor(self):
        return Tensor(self.numpy())


class Tensor:
    """One-use CPU DLPack producer. Stream coordination belongs to device adapters."""

    def __init__(self, view):
        self._view = view

    def __dlpack_device__(self):
        return (1, 0)

    def __dlpack__(self, *, stream=None, max_version=None, dl_device=None, copy=None):
        if stream is not None or dl_device not in (None, (1, 0)):
            raise BufferError(messages.CPU_ONLY)
        if self._view is None:
            raise BufferError(messages.TENSOR_CONSUMED)
        result = self._view.__dlpack__(max_version=max_version, dl_device=dl_device, copy=copy)
        self._view = None
        return result
