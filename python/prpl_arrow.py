"""Transfer sliced int64 record batches through PRPL's Arrow C Data interface."""

import ctypes as c

import pyarrow as pa
from pyarrow.cffi import ffi
import pyarrow.parquet as pq

if __package__:
    from . import prpl_interop_messages as messages
else:
    import prpl_interop_messages as messages


def _address(pointer):
    return int(ffi.cast("uintptr_t", pointer))


def transfer(library, batch):
    """Move a C export of batch and preserve its buffers, values and null offsets."""
    operation = library.native.prpl_arrow_transfer_v1
    operation.argtypes = [c.c_void_p] * 3
    operation.restype = c.c_uint32
    source = ffi.new("struct ArrowArray *")
    schema = ffi.new("struct ArrowSchema *")
    destination = ffi.new("struct ArrowArray *")
    try:
        batch._export_to_c(_address(source), _address(schema))
        status = operation(_address(source), _address(schema), _address(destination))
        if status == 2:
            raise TypeError(messages.ARROW_LAYOUT)
        if status:
            raise BufferError(messages.BUFFER_STATUS.format(status))
        return pa.RecordBatch._import_from_c(_address(destination), _address(schema))
    finally:
        for pointer in (source, destination, schema):
            if pointer.release:
                pointer.release(pointer)


def releases(library):
    count = library.native.prpl_arrow_releases_v1
    count.argtypes = []
    count.restype = c.c_uint64
    return count()


def decode_parquet(path):
    """Count unique decoded Arrow buffer bytes separately from encoded file bytes."""
    table = pq.ParquetFile(path).read()
    return table, table.get_total_buffer_size()
