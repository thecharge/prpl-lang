# Version 1 buffer checks

Run `bash scripts/verify_buffers.sh target/debug/prpl` on Linux x86-64.
The [guide](../../../docs/guides/ffi-and-interop.md) explains the inputs and expected values.
The [replay](../../../tests/hooks/test_buffer_guide.py) compiles its exact programs in a temporary directory.
The earlier guide used an incorrect header name and symbol prefix.
The first corrected scalar example found missing UTF-8 and list helpers in a minimal library.
The shared runtime now uses the common UTF-8 validator and core list access.
Both scalar callers returned 45. Python also returned the expected reversed slice and incremented values.

## Ownership

The [generated declarations](../../../crates/prpl-backend-c11/c_src/shared_buffer.h) describe a one-dimensional native-endian CPU layout.
The [C consumer](../../../tests/language/native_buffers/consumer.c) verified all field offsets and the 64-byte handle.
It rejected invalid versions, oversized counts, impossible positive and negative strides, and an unaligned borrow.
Allowing a copy produced identical bytes in aligned storage.
An incomplete UTF-8 character failed validation. Four valid bytes including an embedded zero survived a copy.

The C producer returned a clone and released the original. Moving the clone twice failed on the second try.
The last release ran the producer callback once. An empty view was valid.
The checked PRPL function returned a fault on integer overflow and accepted a corrected value above 32 bits.
The [C++ caller](../../../tests/language/native_buffers/consumer.cpp) borrowed three alternating elements and checked 5, 7 and 9.
The generated C and its C consumer also passed AddressSanitizer and UndefinedBehaviorSanitizer.
The CLI rejected blocked and colliding header destinations. Repair produced a loadable library.

## Python and native exchange

All seven [Python tests](../../../python/test_prpl_buffers.py) passed with NumPy 2.2.6, PyArrow 19.0.1 and CFFI 1.17.1.
A read-only NumPy view shared its address with the producer and saw changes through the original array.
It pinned the producer across collection and released it after the last view disappeared.
The PRPL list transform materializes both sides and reports a copy.

The [Arrow C Data interface](https://arrow.apache.org/docs/format/CDataInterface.html) moved two signed integer columns with offsets one and two.
The validity and data addresses stayed equal. Null positions survived collection and the release callback ran once.
The bridge rejected a text column without consuming its source.
The separate Parquet fixture encoded 775 bytes and decoded into 50 bytes of distinct column storage.

The [DLPack protocol](https://dmlc.github.io/dlpack/latest/python_spec.html) used NumPy's CPU adapter.
A 16-byte stride and address survived transfer. The producer refused a second consumption, GPU request and device stream.
A misaligned view required an explicit copy. Device transfers, asynchronous completion and other platforms remain unverified.
The checked status boundary covers integer list transforms. Legacy scalar calls lack this fault channel.

## Installed guide replay

For 31.21 and 31.23 the locally installed Linux compiler had digest
`69e01e70abd57711aed71cf286a3851fddb587cde4911996f2c1f802f9985232`.
The [guide replay](../../../tests/hooks/test_buffer_guide.py) ran with `--native-only` against that installation.
In an empty directory it generated both headers and libraries, linked the C and C++ consumers and ran them.
The C program returned 45. The [archive verification](../../../scripts/verify_linux_archive.sh) now repeats this step.

The full buffer script ran against the same executable. All seven Python integration tests passed.
The new guide program read offset one, matched both addresses, and kept the missing row between 2 and 6.
The release count stayed at zero after deleting the source and reached one after deleting the reader.
The independent integration test also rejected text, retained its source and accepted two sliced integer columns.
This compiler predates the new OTLP command. Repeat the archive checks for the release candidate.
