# Call PRPL from C, C++ and Python

A shared library lets another program call a compiled PRPL function inside its own process.
The header tells C and C++ which arguments to pass. Python can load the same functions with `ctypes`.

## Start with three numbers

Save this program as `math_lib.prpl`. The function adds the first two numbers before multiplying by the third.

```prpl local
export fn add_scaled(a: int, b: int, scale: int): int {
    return (a + b) * scale
}
```

On Linux, run this command in the directory containing the file. It creates `libmath_lib.so` and `math_lib.h`.

```bash
prpl build --shared --level 2 math_lib.prpl -o libmath_lib.so
```

Save the following caller as `main.c`. The exported scalar function keeps its PRPL name.

```c
#include "math_lib.h"
#include <inttypes.h>
#include <stdio.h>

int main(void) {
    printf("result = %" PRId64 "\n", add_scaled(10, 5, 3));
    return 0;
}
```

Build and run it from that directory. The output is `result = 45`.

```bash
cc main.c -L. -lmath_lib -Wl,-rpath,'$ORIGIN' -o call_prpl
./call_prpl
```

Python needs the argument widths and the return type. This caller also prints `result = 45`.

```python
import ctypes as c

lib = c.CDLL("./libmath_lib.so")
lib.add_scaled.argtypes = [c.c_int64, c.c_int64, c.c_int64]
lib.add_scaled.restype = c.c_int64
print("result =", lib.add_scaled(10, 5, 3))
```

## Pass every second reading

The following example uses the alpha.8 development compiler on Linux x86-64.
Start in the repository root. The file `tests/language/native_buffers/series.prpl` contains this function.

```prpl local
export fn next_values(values: int[]): int[] {
    let mut result: int[] = []
    for value in values {
        result = result.push(value + 1)
    }
    return result
}
```

Build the library. Then compile the C++ caller that checks the values and releases both handles.

```bash
prpl build --shared --level 2 tests/language/native_buffers/series.prpl -o libseries.so
c++ -std=c++17 -I. tests/language/native_buffers/consumer.cpp ./libseries.so -o read_series
./read_series
```

The C++ caller stores `[0, 4, 0, 6, 0, 8]`. Each number takes eight bytes.
An offset of eight starts at 4. A stride of sixteen skips the zeros and visits 4, 6 and 8.
A count of three stops there. The function returns 5, 7 and 9.

Use NumPy 2.2.6 for this Python example. A negative stride visits the same readings in reverse.
The first print shows `[8, 6, 4]`. The second shows `[9, 7, 5]`.

```python
import numpy as np
from python.prpl_buffers import Library

lib = Library("./libseries.so")
readings = np.array([0, 4, 0, 6, 0, 8], dtype=np.int64)
source = lib.borrow(readings[::-2], copy=False)
result = lib.transform("next_values", source)
view = result.numpy()
print(source.numpy().tolist())
source.close()
result.close()
print(view.tolist())
```

The borrowed input shares the original storage. The transform builds a PRPL list and copies its result into owned storage.
The read-only NumPy view keeps that storage alive after `result.close()`. Release the view when you finish reading.

## Choose who releases the memory

| Operation | What you own afterward |
| --- | --- |
| Import with `PRPL_V1_NO_COPY` | On success, the last handle calls your release function. Misalignment returns `PRPL_V1_ALIGNMENT`. |
| Import with `PRPL_V1_ALLOW_COPY` | If the result is `PRPL_V1_COPIED`, you still own the original storage. |
| Clone a live handle | Both handles share the storage. Release each once. |
| Move a live handle | Only the destination stays live. A second move returns `PRPL_V1_STATE`. |
| Call `prpl_v1_next_values` | A successful call returns `PRPL_V1_COPIED` and a new output handle. |

Zero-initialize each output handle. Never copy a live handle by assigning its structure.
Keep the source allocation stable while borrowed. Serialize access to the same handle.
Use `prpl_buffer_release_v1` for handles and `prpl_free` for legacy allocated scalar strings.

Adding one to the largest signed 64-bit integer produces `PRPL_V1_FAULT` at this checked entry point.
The output stays empty. Correct the input before calling again.
Legacy scalar exports lack that status channel. Use the UTF-8 buffer kind when a payload contains a zero byte.

## Exchange columns and tensors

The Python adapter in `python/prpl_arrow.py` exchanges Arrow batches containing signed 64-bit columns.
A sliced column keeps its starting offset and the bitmap that identifies missing rows.
Decoding a Parquet file creates new buffers. Use `decode_parquet` to measure their combined size.

### Watch the last reader release a column

Reuse `libseries.so` from the readings example. Save this program as `borrow.py` in the repository root.
Use PyArrow 19.0.1, CFFI 1.17.1 and NumPy 2.2.6. Run `python borrow.py`.

The first row contains an old reading. Skip it and pass three rows through the library.
One row has no reading. Arrow stores that information separately from the numbers.

```python
import gc
import pyarrow as pa
from python import prpl_arrow
from python.prpl_buffers import Library

lib = Library("./libseries.so")
column = pa.array([99, 2, None, 6], type=pa.int64()).slice(1, 3)
batch = pa.record_batch([column], names=["qty"])
start = prpl_arrow.releases(lib)
reader = prpl_arrow.transfer(lib, batch)
print(reader.column(0).offset)
print([a.address == b.address for a, b in
       zip(column.buffers(), reader.column(0).buffers(), strict=True)])
del column, batch
gc.collect()
print(reader.to_pydict(), prpl_arrow.releases(lib) - start)
del reader
gc.collect()
print(prpl_arrow.releases(lib) - start)
```

The offset is `1`. The two `True` values show that both the missing-row bitmap and the numbers share storage.
The reader prints `{'qty': [2, None, 6]} 0` even after Python drops the original batch.
The library holds the exported batch until the last reader lets go.
The final `1` counts one release callback. It counts exports, so it cannot tell you how many bytes became free.

Try a text column instead. The adapter raises `TypeError` before transferring ownership.
The original batch stays readable. Restore the integer column to run the example again.

### Share a CPU tensor

For CPU tensors, `source.tensor()` provides a single DLPack transfer. Consume it once with `np.from_dlpack`.
The adapter rejects GPU devices and device streams. It preserves supported noncontiguous CPU layouts.

Run `bash scripts/verify_buffers.sh target/debug/prpl` to replay the checks with a local compiler, C, C++ and uv.
The checks use NumPy, PyArrow and CFFI in an isolated Python environment.

## Train and replace a byte-level tokenizer

A tokenizer maps text to integer IDs. Byte pair encoding (BPE) starts with one symbol per byte.
Training repeatedly joins frequent neighboring symbols. An ID only has meaning with the model that assigned it.
Keep the model alongside any saved IDs.

From the repository root, build the shared library in a fresh directory.

```bash
mkdir -p target/tokenizer-demo
prpl build --shared --level 2 examples/bpe_tokenizer/ffi/lib.prpl -o target/tokenizer-demo/libprpl_bpe.so
```

Save this example as `tokenize_demo.py` in the repository root.
Run `uv run --no-project --with tokenizers==0.21.4 python tokenize_demo.py` on Linux.
Python calls the PRPL trainer in the shared library. Hugging Face reads the resulting file independently.

```python
import json
from pathlib import Path
from tokenizers import Tokenizer
from examples.bpe_tokenizer.python.prpl_bpe import PrplBpeTokenizer

work = Path("target/tokenizer-demo")
base = Path("examples/bpe_tokenizer/tokenizer.json")
with PrplBpeTokenizer(work / "libprpl_bpe.so", base) as tok:
    ids = tok.encode("Hello, PRPL!")
    print(ids)
    print(tok.decode(ids))
    corpus = "ab cd ef gh ab cd ef gh\nhello 123 hello 123 café\n" * 4
    trained = tok.train(corpus, 282)
    model = work / "trained.json"
    model.write_text(json.dumps(trained, ensure_ascii=False), encoding="utf-8")
    reference = Tokenizer.from_file(str(model))
    held_out = ["hello café", "", "ghab", "Здравей"]
    expected = [reference.encode(row).ids for row in held_out]
    with PrplBpeTokenizer(work / "libprpl_bpe.so", model) as candidate:
        assert candidate.encode_batch(held_out) == expected
    tok.reload(model)
    assert tok.encode_batch(held_out) == expected
    print(tok.vocab_size, [tok.decode(row) for row in expected])
```

The original model prints `[39, 1104, 296, 11, 984, 0]` and then `Hello, PRPL!`.
The trainer runs out of pairs at 275 symbols. The last line prints 275 followed by all four original strings.
If a replacement fails to load, `reload` raises `ValueError` and keeps the previous handle active.
Leaving a `with` block releases that model slot.

Use `encode_batch_offsets` for packed IDs. Each adjacent pair of offsets selects one row, including empty rows.
For raw input, use `encode_bytes` and `decode_bytes` together. They preserve incomplete characters and zero bytes.
Text decoding raises `UnicodeDecodeError` for incomplete UTF-8.
In PRPL, check `bpe.last_error()` after decoding an empty string. Invalid IDs report `decode.ids` and invalid text reports `decode.text`.

### Read UTF-8 in chunks

Pass an iterator of byte chunks to `tok.encode_stream(chunks)`. Each result contains an ID and two byte positions.
Slice the original bytes from the first position up to the second. Several IDs can cover one character.
The scanner retains incomplete characters and pending merges across reads.
It can emit a complete line when the next byte proves the boundary is safe.
If 65,536 pending bytes have no safe boundary, continuing raises `BufferError`.
Use whole-input encoding for longer unbroken text. A reload invalidates the previous stream.

The project tokenizer splits identifiers, numbers, punctuation and spaces before merging.
The multilingual example first combines equivalent Unicode spellings with NFC.
For example, a separate acute accent and its preceding e can become one é.
In PRPL, `bpe.offsets(0, input, true)` includes both original characters in that range.
Pass `false` for byte positions in the normalized result. Positions are flat pairs with an exclusive end.
