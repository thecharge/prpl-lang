# Byte-level tokenizer checks

Section 15 builds on the [buffer checks](buffers.md). Use a Linux x86-64 checkout with the local compiler, uv and GCC.
Run `bash scripts/verify_bpe.sh target/debug/prpl`. For the third reference add `--gpt2 /path/to/tokenizer.json`.
Run `cargo test --locked -p prpl-stdlib --lib` and `cargo test --locked -p prpl-backend-c11 --test c11_codegen_unit shared_bpe_concurrent`.

## Independent models and inputs

Checks 15.1–4 use [the example](../../../examples/bpe_tokenizer/core/bpe_test.prpl) and [the independent reader](../../../tests/language/bpe/reference.py).
The example passed one unit test and one integration test. The negative unit fixture still produced E043.
Hugging Face tokenizers 0.21.4 reproduced all 15 ID and offset arrays per model.
The reference files store character offsets, model hashes and pipeline hashes after serialization.

| Reference | Input SHA-256 | Serialized pipeline SHA-256 |
| --- | --- | --- |
| [Project](../../../tests/language/bpe/project.json), 2,048 tokens | `ce445121a1417ca22b04600198268d19d49cbf202122d87f29d8365c3f250c16` | `4ee89172e684e171210ccec574ab937eaf283575728f38ec6ed4a28e1af6bad7` |
| [GPT-2](../../../tests/language/bpe/gpt2.json), 50,257 tokens | `8414cab924d8b9b33013f0d221c5862f365ee9be39c5c2bfae8a5a9e970478a6` | `11e818f948f43497f364722def50c13f419158554961ee4bb095fbd3350895c3` |
| [Multilingual](../../../tests/language/bpe/normalized.json), 288 tokens | `4bcc483cd255ba43d49f64290ead490157a59144976a4eafbce4fdb679051196` | Same as input |

Use the [pinned GPT-2 file](https://huggingface.co/openai-community/gpt2/resolve/607a30d783dfa663caf39e06633721c8d4cfcd7e/tokenizer.json) under the [model card’s MIT license](https://huggingface.co/openai-community/gpt2).
The reader checks its digest before parsing. The example runs without downloading that file.
The [multilingual model](../../../tests/language/bpe/multilingual.json) uses six original project sentences repeated four times.
It uses NFC, byte mapping without a prefix or regex splitting, then byte decoding.
It adds no special tokens or postprocessing. Its training text and generated model share the project license.

## Loading and inference

For 15.5–8 and 15.17, [backend checks](../../../tests/hooks/test_bpe_models.py) ran the VM, generated C and LLVM without cached builds.
The project model matched every independent ID through the default and explicit handles.
A 1,026-byte repetition of `abc` previously returned 685 native IDs. Removing the 512-byte split restored all 684 expected IDs.
The [Rust loader](../../../crates/prpl-stdlib/src/bpe/model.rs) and [C loader](../../../crates/prpl-backend-c11/c_src/bpe_model.c) prepare candidates before replacement.
Each rejected 22 bad inputs, including a 64 MiB file plus one byte. All retained the cached six IDs for `Hello, PRPL!`.
A valid reload cleared the error. Invalid IDs and incomplete characters returned separate errors. The next valid decode returned £.

For 15.15–16 and 15.23, [Rust tests](../../../crates/prpl-stdlib/src/bpe/tests.rs) compared six repeated inputs against exhaustive rescanning.
The queue prioritizes rank then left position. It discards stale neighbors.
After 9,000 distinct inputs the cache evicted the original entry. Recalculation matched the original IDs.
Both caches cap live key and ID payloads at 1 MiB and 16,384 entries. Larger pieces than 256 bytes bypass caching.
Tables and unused capacity cost more memory. Native scratch scales with the longest piece and is released per piece.

## Native calls and training

### Three supported profiles

Checks 15.9–13, 15.28 and 15.34 use all three references.
The [VM](../../../crates/prpl-stdlib/src/bpe/unicode.rs) and [C engine](../../../crates/prpl-backend-c11/c_src/bpe_unicode.c) share Unicode 15.0 data.
Run `python3 scripts/generate_bpe_unicode.py` with that database to check all three tables.
See [Unicode normalization](https://www.unicode.org/reports/tr15/) and the [pinned split rules](https://github.com/huggingface/tokenizers/blob/v0.21.4/tokenizers/src/pre_tokenizers/byte_level.rs).
The reference and native binding agreed on 2,061 canonical decomposition inputs plus seven edge cases.
The project, GPT-2 and multilingual models each matched all 15 independent ID arrays on VM, C11 and LLVM.
Tests converted reference character positions to byte ranges. A composed character also covers its combining mark in the original source.
Decoded ranges refer to the normalized string. All 45 texts matched both ranges and decoded results on every engine.

The GPT-2 marker between x and y gives [87, 50256, 88]. Literal encoding gave nine ordinary IDs.
Four pairs per model matched the independent IDs, segment numbers, attention masks and special token masks.
An input marker belongs to its original sequence. The postprocessor inserts no extra tokens.
Unsupported stages failed at their paths, including indices 0 and 1 of the split sequence.

### Bounded scanning

Checks 15.19 and 15.35 exercise [the native scanner](../../../crates/prpl-backend-c11/c_src/shared_bpe.c).
It emits complete runs after a safe newline. Whole-input models must also exclude vocabulary merges across a newline.
Each call accepts at most 65,536 pending bytes. An unresolved longer run returns a bounds error.
This cap describes pending input. The merge queue also needs one node and up to three candidates per processed byte.
Normalization reserves space for up to four decomposed scalars and sixteen encoded bytes per input byte.

Every byte split of the multilingual stream matched the one-call triples for the project and NFC models.
Four consecutive 63,001-byte lines arrived in 4,093-byte chunks. All IDs and absolute offsets matched their separate references.
An unbroken 65,537-byte input failed. Exactly 65,536 bytes succeeded and a subsequent one-byte read recovered.
The sanitizer caller also rejected an unfinished UTF-8 character and accepted a corrected call.

### Resource ownership

The [Python tests](../../../tests/language/bpe/test_native.py) cover 15.14, 15.18, 15.20–22, 15.24, 15.26–27, 15.33 and 15.37.
All 256 bytes matched independently mapped token IDs and decoded exactly. Three incomplete UTF-8 prefixes survived raw decoding.
Offset batches preserved zeros, separators and trailing empty rows. Both concurrent models returned their own IDs for 1,000 batches each.
Each returned buffer was freed once, including injected conversion failures.
Three warmups preceded ten reloads with 4,000 disjoint rows each.
Resident memory ranged from 36,528 to 38,460 KiB during those ten cycles. The test allows an 8 MiB spread.

Five training runs on the ordered 200-byte corpus produced the same 275 tokens and merge ranks.
Compact UTF-8 JSON had SHA-256 `c263fe37d0096da320e69c7409f564f572caa2c7df032c40dae3382fddec27e3`.
The independent reader and native handle matched all six held-out rows.
The [guide](../../../docs/guides/ffi-and-interop.md) covers 31.24–25. The replay copies only source files and the original model into a fresh directory.

For 15.32 the replay built the [local service](../../../examples/bpe_tokenizer/service/main.prpl) from clean sources.
It loaded the freshly trained artifact and served four held-out requests over loopback HTTP.
The first version silently converted a number to text. Adding request validation rejected both numeric and oversized content.
The final valid request returned exactly the independent IDs and vocabulary size.

For 15.25, 15.29 and 15.36 the [C caller](../../../tests/language/bpe/consumer.c) ran under ASan with UBSan, then ThreadSanitizer.
Three readers checked complete arrays during 20 model replacements. Stale generations and double closes returned state errors.
Random byte round trips used seed 802 in both C and Python.
ThreadSanitizer initially failed before main due to an address mapping conflict.
The test uses the HTTP suite’s process-local `setarch -R` invocation for that executable.

## Measurement

For 15.30–31 run `uv run --no-project --with tokenizers==0.21.4 python examples/bpe_tokenizer/bench_bpe.py --receipt /tmp/bpe.json`.
One local run wrote `target/peripheral-check.nQ4EGfwS/bench15.json`. Its source corpus predates the new guide.
Corpus SHA-256 was `5e066bef056b740fdeef6800cc59640c5ce74e123cc222d66472d49b690cbc66`.
All three readers agreed on 415,112 IDs from 23,990 rows.
PRPL loaded in 6.85 ms and trained the small example in 2.80 ms.
First and warm batches took 36.56 and 32.31 ms. Decoding 500 rows took 4.25 ms.
A separate call spent 3.85 ms packing, 5.06 ms in native code and 16.70 ms converting and freeing.
The benchmark compares nested Python lists. Different vocabularies and packed results have separate fields.
These observations describe one host and one run. The public benchmark receipt remains unchanged.
