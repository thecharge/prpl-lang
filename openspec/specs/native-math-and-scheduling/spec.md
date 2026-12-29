# Specification: Native Math And Scheduling

## Purpose

Define the native math and scheduling requirements for PRPL.

## Requirements

### Requirement: Native math availability
PRPL SHALL expose typed math operations through one compiler catalog with explicit support by target, precision and execution mode.

#### Scenario: Compile a portable program
- **WHEN** a program uses the supported scalar and array forms on each hosted platform
- **THEN** the installed toolchain builds a native executable without Python, a Rust runtime or a mandatory accelerator SDK
- **AND** results satisfy the same published precision, unit and exceptional-value rules

#### Scenario: Check an unavailable operation
- **WHEN** a browser, MCU or GPU target lacks the requested operation or precision
- **THEN** explicit selection fails with the source location, missing capability and supported choices
- **AND** automatic selection discloses any fallback without reducing precision

### Requirement: Bounded CPU parallelism
The runtime SHALL share one CPU budget across parallel operations, nested library calls and sockets.

#### Scenario: Place work
- **WHEN** a machine has two memory nodes and the process can use only a subset of cores
- **THEN** worker placement respects that subset and the active cap
- **AND** each chunk has one owner and deterministic reductions preserve the declared merge order

#### Scenario: Lose topology information
- **WHEN** the operating system cannot provide memory locality
- **THEN** a bounded shared queue completes the same work and reports unknown locality

### Requirement: Explicit device groups
The runtime SHALL plan disjoint work across selected CPUs and GPUs with visible transfer paths and bounded memory per device.

#### Scenario: Partition uneven work
- **WHEN** two CUDA devices, two HIP devices or a mixed CPU and GPU group process an uneven batch
- **THEN** every element has one final result in input order
- **AND** the trace identifies each physical device, completed range, byte count and synchronization event

#### Scenario: Transfer without peer access
- **WHEN** direct peer access is unavailable or devices use different providers
- **THEN** a bounded host transfer preserves bytes and ordering or the operation fails before publishing any result

#### Scenario: Device loss
- **WHEN** one selected device fails after another finishes
- **THEN** explicit group execution discards incomplete output and releases all reservations
- **AND** automatic execution retries only pure work with private outputs and records the actual route

### Requirement: Native specialization
A specialized kernel SHALL preserve the portable ABI and math contract on each advertised target.

#### Scenario: Select a kernel
- **WHEN** a candidate uses compiler vectorization, intrinsics or handwritten assembly
- **THEN** instruction inspection, ABI checks, boundary cases and matched timings establish eligibility for that target and input range
- **AND** a missing instruction or failed performance comparison keeps the verified baseline active

#### Scenario: Install a portable binary
- **WHEN** a user runs a package on the minimum supported CPU
- **THEN** startup and dispatch execute without specialized instructions before the capability check
- **AND** removing optional drivers does not prevent CPU execution
