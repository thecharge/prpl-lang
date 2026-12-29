# Specification: Byte Level Tokenization

## Purpose

Define the byte level tokenization requirements for PRPL.

## Requirements

### Requirement: Byte-level model compatibility
The existing BPE project SHALL validate each supported tokenizer pipeline and match independent token IDs and offsets.

#### Scenario: Load a model
- **WHEN** a supported byte-level model loads with special tokens and normalization
- **THEN** encoding matches the pinned independent tokenizer across multilingual text, code and whitespace
- **AND** invalid model updates identify the bad stage and preserve the previous model

#### Scenario: Preserve batch boundaries
- **WHEN** a batch contains empty rows, embedded NUL, separator bytes and split UTF-8
- **THEN** length-delimited calls preserve every row and streaming agrees with whole-input IDs and offsets
- **AND** invalid IDs fail explicitly and a later decode succeeds

### Requirement: Training and service lifecycle
Training SHALL be reproducible and inference SHALL bound model, cache, scratch and foreign buffer lifetimes.

#### Scenario: Repeat training
- **WHEN** the same ordered corpus trains twice with fixed settings
- **THEN** serialized vocabulary and merge ranks match
- **AND** an independent reader reloads the result and matches the held-out token IDs

#### Scenario: Concurrent inference
- **WHEN** two models serve interleaved calls during reload and close
- **THEN** responses stay isolated, stale handles fail and memory plateaus under the declared cap
- **AND** cold load, warm inference and foreign conversion have separate timings
