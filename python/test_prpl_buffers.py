"""Run against the shared library compiled from tests/language/native_buffers."""

from array import array
import gc
from pathlib import Path
import sys
import tempfile
import unittest
import weakref

import numpy as np
import pyarrow as pa
import pyarrow.parquet as pq

from prpl_buffers import Library, _PINS
import prpl_arrow


LIBRARY = Library(sys.argv.pop(1))


class Buffers(unittest.TestCase):
    def tearDown(self):
        gc.collect()
        self.assertEqual(len(_PINS), 0)

    def test_share_and_release(self):
        original = array("q", [3, 5, 7, 9])
        ref = weakref.ref(original)
        source = LIBRARY.borrow(original, copy=False)
        self.assertFalse(source.copied)
        view = source.numpy()
        self.assertEqual(view.ctypes.data, original.buffer_info()[0])
        original[1] = 17
        self.assertEqual(view[1], 17)
        with self.assertRaises(ValueError):
            view[1] = 8
        with self.assertRaises(ValueError):
            view.setflags(write=True)
        source.close()
        with self.assertRaises(BufferError):
            source.numpy()
        del original, source
        gc.collect()
        self.assertIsNotNone(ref())
        self.assertEqual(view.tolist(), [3, 17, 7, 9])
        del view
        gc.collect()
        self.assertIsNone(ref())

    def test_alignment(self):
        original = np.ndarray(3, dtype=np.int64, buffer=bytearray(25), offset=1)
        original[:] = [2, 4, 6]
        with self.assertRaises(BufferError):
            LIBRARY.borrow(original, copy=False)
        repaired = LIBRARY.borrow(original)
        self.assertTrue(repaired.copied)
        self.assertNotEqual(repaired.numpy().ctypes.data, original.ctypes.data)
        self.assertEqual(repaired.numpy().tolist(), [2, 4, 6])
        with self.assertRaises(BufferError):
            LIBRARY.borrow(np.ones((2, 3)))
        with self.assertRaises(BufferError):
            LIBRARY.borrow(np.ones(3, dtype=np.int16))
        self.assertEqual(LIBRARY.borrow(b"").numpy().size, 0)

    def test_transform(self):
        values = np.array([3, 0, 5, 0, 2**63 - 1], dtype=np.int64)
        source = LIBRARY.borrow(values[::-2])
        with self.assertRaisesRegex(BufferError, "status 8"):
            LIBRARY.transform("next_values", source)
        values[-1] = 2**40
        result = LIBRARY.transform("next_values", source)
        self.assertTrue(result.copied)
        view = result.numpy()
        result.close()
        self.assertEqual(view.tolist(), [2**40 + 1, 6, 4])

    def test_dlpack(self):
        values = np.arange(10, dtype=np.float64)[1::2]
        source = LIBRARY.from_dlpack(values)
        self.assertFalse(source.copied)
        tensor = source.tensor()
        source.close()
        with self.assertRaises(BufferError):
            tensor.__dlpack__(stream=1)
        with self.assertRaises(BufferError):
            tensor.__dlpack__(dl_device=(2, 0))
        result = np.from_dlpack(tensor, copy=False)
        self.assertEqual(values.ctypes.data, result.ctypes.data)
        self.assertEqual(result.strides, (16,))
        self.assertFalse(result.flags.writeable)
        with self.assertRaises(BufferError):
            np.from_dlpack(tensor, copy=False)
        values[2] = 79
        del values, source, tensor
        gc.collect()
        self.assertEqual(result.tolist(), [1, 3, 79, 7, 9])

    def test_dlpack_copy_policy(self):
        misaligned = np.ndarray(2, dtype=np.float64, buffer=bytearray(17), offset=1)
        misaligned[:] = [3., 7.]
        with self.assertRaises(BufferError):
            LIBRARY.from_dlpack(misaligned, copy=False)
        repaired = LIBRARY.from_dlpack(misaligned, copy=True)
        self.assertTrue(repaired.copied)
        self.assertEqual(repaired.numpy().tolist(), [3., 7.])

    @staticmethod
    def batch():
        return pa.record_batch([
            pa.array([99, 2, None, 6, 7]).slice(1, 3),
            pa.array([99, 99, None, 10, 11]).slice(2, 3),
        ], names=["qty", "cost"])

    def test_arrow(self):
        count = prpl_arrow.releases(LIBRARY)
        bad = pa.record_batch([pa.array(["bad"])], names=["s"])
        with self.assertRaises(TypeError):
            prpl_arrow.transfer(LIBRARY, bad)
        self.assertEqual(bad.column(0).to_pylist(), ["bad"])
        self.assertEqual(count, prpl_arrow.releases(LIBRARY))
        batch = self.batch()
        result = prpl_arrow.transfer(LIBRARY, batch)
        self.assertEqual(batch, result)
        for i in range(2):
            self.assertEqual(result.column(i).offset, i + 1)
            for before, after in zip(batch.column(i).buffers(), result.column(i).buffers(), strict=True):
                self.assertEqual(before.address, after.address)
        del batch
        gc.collect()
        self.assertEqual(result.to_pydict(), {"qty": [2, None, 6], "cost": [None, 10, 11]})
        del before, after, result
        gc.collect()
        self.assertEqual(prpl_arrow.releases(LIBRARY) - count, 1)

    def test_parquet(self):
        original = pa.Table.from_batches([self.batch()])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "qty.parquet"
            pq.write_table(original, path)
            decoded, size = prpl_arrow.decode_parquet(path)
            self.assertEqual(decoded, original)
            self.assertEqual(size, 2 * (3 * 8 + 1))
            self.assertNotEqual(original.column(0).chunk(0).buffers()[1].address,
                                decoded.column(0).chunk(0).buffers()[1].address)
            print(f"Parquet encoded {path.stat().st_size} bytes, decoded buffers {size} bytes")


if __name__ == "__main__":
    unittest.main()
