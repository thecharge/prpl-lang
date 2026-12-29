# Specification: Buffer Interop

## Purpose

Define the zero-copy buffer, Arrow C Data Interface, and DLPack interoperability requirements for PRPL across C, Python, and device consumers.

## Requirements

### Requirement: Owned and borrowed buffers
PRPL SHALL exchange versioned buffers with C and Python consumers without losing ownership or layout information.

#### Scenario: Borrow and release
- **WHEN** a consumer borrows a contiguous array and the producing scope exits
- **THEN** the view stays valid until release and storage is reclaimed exactly once

#### Scenario: Represent a slice
- **WHEN** a consumer requests a strided or misaligned view
- **THEN** the descriptor preserves supported strides or reports a necessary copy
- **AND** forbidding that copy fails without changing either owner

### Requirement: Column and device exchange
Interop SHALL preserve Arrow validity and DLPack device and stream semantics.

#### Scenario: Move a nullable batch
- **WHEN** an Arrow consumer imports a sliced batch and exports it back
- **THEN** offsets, validity and values match and the release callback runs once
- **AND** a Parquet round trip reports materialization separately

#### Scenario: Transfer a tensor
- **WHEN** a producer and consumer use different streams on the same supported device
- **THEN** the consumer observes completed writes and disposal waits for outstanding work
- **AND** an incompatible device request fails without leaking a handle
