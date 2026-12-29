# Specification: Execution Guides

## Purpose

Define the execution guides requirements for PRPL.

## Requirements

### Requirement: Inspect concurrency
The cap guide SHALL explain the problem, worker limit, scheduling and output order from an actual execution.

#### Scenario: Change the limit
- **WHEN** a reader runs the same numbered inputs with cap 1, cap 2 and cap 0
- **THEN** the view shows the requested limit, resolved capacity, start and finish events and emission order
- **AND** the observed active count stays within capacity and each emitted value links to its input
- **AND** the explanation distinguishes concurrent work from guaranteed parallel execution and distributed stages

#### Scenario: Observe failed work
- **WHEN** a worker fails or a run is cancelled
- **THEN** the guide explains the observed effect on pending work and shows a successful retry

### Requirement: Inspect memory ownership
The memory guide SHALL explain a scope, allocation, lifetime, budget, ownership transfer and cleanup before introducing backend choices.

#### Scenario: Follow a returned value
- **WHEN** the reader follows the Decimal total from the JSONL example across a bounded scope
- **THEN** the explanation shows where the value lives before and after return and verifies its value after another allocation
- **AND** both tree and slab runs keep 100.50

#### Scenario: Change a budget
- **WHEN** a reader lowers a limit below the measured requirement and restores it
- **THEN** the example displays the actual failure or fallback, then a successful run
- **AND** the figure distinguishes measured usage, configured limit and process RSS

#### Scenario: Choose storage
- **WHEN** a reader compares tree, slab, fixed slab, heap, Ring, Board and disk spill
- **THEN** the guide separates allocation policy from data structures and persistence
- **AND** each advertised choice includes configuration, applicability, observed output and a documented limit

### Requirement: Compile and inspect OpenTelemetry
Readers SHALL be able to trace compilation and then run the compiled binary independently from the CLI.
The guide SHALL explain native run, VM and profile output separately.

#### Scenario: Trace the build
- **WHEN** a reader follows the build commands in evidence.md
- **THEN** the trace identifies parse and lowering, C emission and native compilation
- **AND** the example shows the executable path and differentiates compiler work from application work

#### Scenario: Inspect a standalone program
- **WHEN** a reader runs that executable with file output and opens the recorded trace
- **THEN** stdout contains the expected sum and a separate file contains named spans
- **AND** the guide links each actual source annotation, trace ID, parent, duration and unit to a visible event

#### Scenario: Compare other modes
- **WHEN** the reader switches among native run, VM, profile, stream and off modes
- **THEN** the output locations and event types match captured evidence for each mode
- **AND** the guide explains how to recover from missing traces and distinguishes local JSON lines from collector ingestion

### Requirement: Evidence for every illustration
Every documentation illustration SHALL answer a named question with verifiable source, input, observed state and output.
The portal SHALL remove speculative or unrelated artwork.

#### Scenario: Inspect and change a run
- **WHEN** a reader steps through a slice, cap, memory, HTTP, trace or distributed example
- **THEN** each step highlights the source line and the state change it caused
- **AND** changing a supported input updates the actual result and clears stale states
- **AND** captured runs identify the backend, inputs, source revision and measurements

#### Scenario: Read without animation
- **WHEN** a reader uses a keyboard, reduced motion or a non-graphical alternative
- **THEN** the same event data, labels and conclusions remain available in reading order

#### Scenario: Reject an unsupported visual
- **WHEN** a capture is missing, mismatched, empty or contradicts the program
- **THEN** the build rejects the illustration and the viewer reports unavailable evidence
- **AND** restoring matching evidence restores the view without simulated results

### Requirement: Embedded and GPU learning paths
The learning portal SHALL teach firmware and accelerated programming from a clean project through observed results.

#### Scenario: First firmware
- **WHEN** a learner selects any published board
- **THEN** the lesson shows tools, pins, entry point, build command, map, memory budget and expected serial output
- **AND** the guide identifies unavailable hardware and includes an oversized-image repair

#### Scenario: First kernel
- **WHEN** a learner opens the GPU path without a discrete GPU
- **THEN** they can calculate SAXPY by hand, run the CPU version and inspect each supported generated format
- **AND** CUDA and ROCm lessons explain installation prerequisites, device checks, transfers, dispatch, synchronization, output and failure recovery

#### Scenario: Follow a buffer
- **WHEN** a reader compares scalar, SIMD, foreign and device execution
- **THEN** the lesson shows allocation, copies, lifetime, actual provider and separately timed stages
- **AND** the user can reproduce the numerical check without interpreting unavailable device data

### Requirement: Reproducible configuration and observability instructions
The guides SHALL document the scope of compile-time permissions, supported settings, structured logging and the exact distinction between trace streams and OTLP export.

#### Scenario: Run the published examples
- **WHEN** a reader follows the package, logging and tracing recipes in VM and compiled modes
- **THEN** the documented permissions, levels, redactions, request parents and span statuses match actual output
- **AND** the OTLP path is verified with an independent receiver
