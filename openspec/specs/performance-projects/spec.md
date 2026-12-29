# Specification: Performance Projects

## Purpose

Define the performance projects requirements for PRPL.

## Requirements

### Requirement: Agent terminal
The native terminal SHALL let a user control concurrent agent sessions, inspect changes and measure local resource use.

#### Scenario: Work with two agents
- **WHEN** a user starts two configured agents in separate workspaces and sends a prompt to each
- **THEN** streamed responses, tool events, permission prompts and terminal output stay with the correct session
- **AND** cancelling one leaves the other responsive and a supported session can resume after restart

#### Scenario: Review an edit
- **WHEN** a live agent proposes changing a fixture and running a test
- **THEN** the user can inspect the diff, deny or approve each action and verify resulting files and exit status
- **AND** rejected or stale changes leave the workspace intact

#### Scenario: Observe the cost
- **WHEN** one agent becomes CPU busy and another allocates memory
- **THEN** per-process samples identify the correct consumers with timestamps, units and peak memory
- **AND** remote and inaccessible processes display unavailable values and replay is clearly labeled

### Requirement: Exact financial processing at scale
The ledger SHALL stream public transaction data and separately benchmark generated events with independent accounting checks.

#### Scenario: Reconcile a correction
- **WHEN** the same source revision is replayed after an addition, correction and deletion
- **THEN** each effect occurs once and independent account totals and balances match
- **AND** a missing prior event, malformed amount or missing exchange rate produces a traceable rejection

#### Scenario: Recover at scale
- **WHEN** an interrupted billion-event workload resumes from a durable checkpoint
- **THEN** its final ledger matches uninterrupted execution under the same memory limit
- **AND** evidence separates real rows, synthetic events, retries, unique accepted events, postings, rejects and spill bytes

### Requirement: Reproducible transformations
The scientific examples SHALL preserve lineage from real source rows to numerical results and exported figures.

#### Scenario: Analyze household energy
- **WHEN** the reader selects complete days and changes the smoothing window
- **THEN** the program shows exclusions, conserved totals, a spectrum and reconstructed values with measured error
- **AND** streaming results match the reference at different batch boundaries

#### Scenario: Analyze fare demand
- **WHEN** a reader selects a zone and forecast horizon
- **THEN** a time-ordered evaluation shows observed demand, predictions, residuals and the seasonal baseline
- **AND** changing future observations cannot change an earlier forecast

### Requirement: Observable gateway delivery
The native gateway SHALL preserve request semantics during normal operation, upstream failures, overload and configuration changes.

#### Scenario: Handle upstream loss
- **WHEN** an upstream exits while identified reads are in flight
- **THEN** the client, gateway and remaining upstream records reconcile with the original issued request set
- **AND** results expose outage throughput, retry attempts, errors, recovery time and missing responses separately

#### Scenario: Avoid duplicate effects
- **WHEN** a write commits and its upstream reply disappears
- **THEN** an ordinary write reports an uncertain result without automatic replay
- **AND** a supported idempotency key resolves through durable upstream state with one committed effect

#### Scenario: Stream while changing configuration
- **WHEN** the user replaces a route while an existing stream is active
- **THEN** the stream finishes on its original route and later requests use the verified replacement
- **AND** a rejected configuration preserves the last valid route and its readiness state

### Requirement: Example and performance publication
Each project SHALL provide a packaged local walkthrough and independently reproducible performance evidence.

#### Scenario: Replay a measurement
- **WHEN** a reader opens an example from its performance chart
- **THEN** source, inputs, command, target, limits and raw measurements match the selected result
- **AND** a changed fixture invalidates the result and a missing measurement displays as unavailable
