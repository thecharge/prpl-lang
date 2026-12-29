# Specification: BPE Tokenizer And Python Bindings

## Purpose

Define the bpe tokenizer and python bindings requirements for PRPL.

## Requirements

### Requirement: Production PRPL BPE tokenizer monorepo with Hugging Face and tiktoken compatibility
The repository SHALL include a production-grade PRPL monorepo (`examples/bpe_tokenizer`) implementing a full byte-level **Byte-Pair Encoding (BPE) Tokenizer** (pre-tokenization via PRPL's hybrid regex engine, byte-level alphabet, BPE merge training, fast merge-rank encoding, exact UTF-8 decoding, special tokens, and multi-core `cap` batch encoding) compatible with Hugging Face `tokenizer.json` and `tiktoken` merge vocabularies, with file-based configuration (`pkg.toml`, `config.json`) and zero-GC arena memory bounds.

#### Scenario: Exact encode/decode round-trip and Hugging Face / tiktoken token-ID parity
- **WHEN** `examples/bpe_tokenizer` loads a standard BPE vocabulary (`tokenizer.json` / `cl100k_base`-style merges) and encodes/decodes Unicode, code, and multilingual text batches
- **THEN** token IDs match the reference tokenizer 1:1, decode round-trips losslessly, and arena memory resets cleanly with zero leaks across batch runs

### Requirement: First-class PRPL C ABI and Python bindings for cross-language embedding
PRPL SHALL support exporting compiled libraries with a clean C ABI (`prpl build --shared` / header generation) and SHALL ship idiomatic **Python bindings** for `examples/bpe_tokenizer` (`encode`, `decode`, `encode_batch`, `train`) demonstrating how PRPL compiles into a drop-in native extension callable from Python and other host languages.

#### Scenario: Python calls PRPL BPE tokenizer directly via native bindings
- **WHEN** a Python script imports the PRPL BPE binding and runs `encode`, `decode`, and `encode_batch` on real text corpora
- **THEN** Python invokes the compiled PRPL shared library with zero-copy/minimal-copy FFI overhead, exact token-ID parity, and bounded native RSS

### Requirement: Head-to-head BPE tokenizer benchmark against Hugging Face `tokenizers` and `tiktoken`
The unified gauntlet SHALL benchmark `examples/bpe_tokenizer` (both native PRPL and via its Python binding) head-to-head against **Hugging Face `tokenizers`** and **`tiktoken`** on real text corpora (single-document encode, parallel batch encode, decode, BPE training, cold load time, and Peak RSS), publishing verified receipts to `site/benchmarks.html`.

#### Scenario: Unified gauntlet verifies BPE tokenizer parity and performance against Rust tokenizers
- **WHEN** `run_gauntlet.sh` executes the BPE tokenizer benchmark suite
- **THEN** PRPL (native + Python binding) passes 100% token-ID equivalence checks against `tiktoken` and Hugging Face `tokenizers` and publishes verified MB/s throughput, latency, and Peak RSS comparisons to the Performance Lab
