# `std/bpe`

Byte-Pair Encoding (BPE) tokenizer loader, encoder, and decoder for LLM workflows.

## When to use

Use `std/bpe` to tokenize text with compatible BPE vocabulary files.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_pair` | `bpe.encode_pair(handle: int, first: text, second: text): record` | Encode two sequences separately and return IDs, segment numbers, attention and special token masks. |
| `encode_literal` | `bpe.encode_literal(handle: int, input: text): list<int>` | Encode the input as ordinary text even when it contains a special marker. |
| `offsets` | `bpe.offsets(handle: int, input: text, original: bool): list<int>` | Return successive start and exclusive end byte offsets in the original or normalized input. |
| `close` | `bpe.close(handle: int): bool` | Release a model handle. The default model and stale handles return false. |
| `last_error` | `bpe.last_error(): text` | Read the failure stage after loading or decoding. A successful load or decode clears the stage. |
| `load` | `bpe.load(path: text): int` | Load a Hugging Face tokenizer.json or flat { vocab, merges } file into slot 0 and return. |
| `load_handle` | `bpe.load_handle(path: text): int` | Load a Hugging Face tokenizer.json into a new multi-model slot and return its handle ID (>= 0). |
| `vocab_size` | `bpe.vocab_size(): int` | Return the number of tokens in the loaded default BPE vocabulary. |
| `encode` | `bpe.encode(input: text): list<int>` | Encode arbitrary UTF-8 text into Hugging Face Byte-Level BPE token IDs. |
| `encode_with` | `bpe.encode_with(handle: int, input: text): list<int>` | Encode UTF-8 text using a specific multi-model BPE tokenizer handle. |
| `encode_flat` | `bpe.encode_flat(joined: text, sep: text): list<int>` | Encode sep-delimited text lines into one flat token-ID list with -1 separators. |
| `decode` | `bpe.decode(ids: list<int>): text` | Decode BPE token IDs back into exact original UTF-8 text. |
| `decode_with` | `bpe.decode_with(handle: int, ids: list<int>): text` | Decode BPE token IDs using a specific multi-model BPE tokenizer handle. |

## Errors, faults, and complexity

- **Errors and faults:** Missing vocabulary files or invalid handles return `IoError` or `ValidationError`.
- **Complexity:** Encoding runs in `O(n log n)` over input UTF-8 bytes.

## Runnable example

```prpl
use `std/bpe`
let size = bpe.vocab_size()
let err = bpe.last_error()
assert(size >= 0 && err.len >= 0, `inspects BPE vocab size and error state`)
print(size)
```

Back to [Standard Library Index](index.md).
