## ADDED Requirements

### Requirement: Range-safe layouts and bounded working storage
Specialized execution SHALL preserve declared arithmetic, reject out-of-range data before storage and keep the original value visible after a failed write.

#### Scenario: Retain and scan compact values
- **WHEN** experimental range storage is enabled and five million bytes or five million plain integers are appended
- **THEN** the peak stays below 10 MB or 50 MB respectively and growth preserves data in existing blocks
- **AND** one million records with three small numeric fields stay below 10 MB and one million short texts below 25 MB
- **AND** the 200-name column uses one byte per row for its codes with dictionary storage measured separately

#### Scenario: Plan a bounded allocation
- **WHEN** size and lifetime information establishes a fixed memory requirement
- **THEN** the compiler reports the peak and rejects provably impossible mandatory budgets
- **AND** dynamic needs and recoverable faults retain runtime checks and no previously sufficient budget fails due to optimization

### Requirement: Bounded map construction
The native runtime SHALL preserve independent map values while reusing uniquely owned storage and indexing keys by hash.

#### Scenario: Append and replace keys in a loop
- **WHEN** a program adds 200000 distinct text keys using `m = map.set(m, key, value)`
- **THEN** the program completes in under one second below 50 MB peak and each key returns its expected value
- **AND** replacing a key preserves length and iteration order without changing a saved copy
- **AND** the report records elapsed time, peak memory, data checks and an equivalent Board run

### Requirement: Compact values and measurable growth
The runtime SHALL preserve independent values when reusing unique storage, share the schema of fixed records, store short text inline and reclaim superseded backing buffers as collections grow.

#### Scenario: Compare a revision to the release
- **WHEN** a program retains 1000, 2000 and 4000 integer elements, floats, map entries, set members, fixed records or short strings
- **THEN** each workload produces the independent expected values before the runner compares memory at consecutive sizes
- **AND** peak growth over 2.5 times at either step fails qualification for each VM and native workload
- **AND** the receipt distinguishes runtime charges, allocated storage and process peak memory and identifies the inputs, toolchain and machine

#### Scenario: Preserve independent values through growth
- **WHEN** an alias is kept before an update, a budget refuses growth or a nested owner exits
- **THEN** every live value stays readable and unchanged except the intended destination of a successful update
- **AND** dynamic records and longer text preserve the language behavior across representation changes

### Requirement: Measured allocation and bounded execution
Runtime profiles SHALL report observed owner, scope, slot and spill counters separately from process memory.

#### Scenario: Charge before use
- **WHEN** a nested allocation exceeds the active budget
- **THEN** the owner refuses it before obtaining storage and a later valid allocation succeeds

#### Scenario: Pressure and recovery
- **WHEN** a workload runs 10,000 tree resets and 100,000 alternating slab pressure events
- **THEN** retained pages plateau and reload never exceeds the budget
- **AND** reported slot changes and pause percentiles agree with independent observations

#### Scenario: Track cache storage
- **WHEN** the eight-lane station workload repeats with the same input
- **THEN** per-worker scratch and shared cache costs appear separately
- **AND** the optimized output matches the independent checksum and sanitizer run

### Requirement: Concurrent HTTP admission and recovery
The HTTP runtime SHALL use consistent route semantics, bounded buffers, deadlines and observable connection reuse.

#### Scenario: Read admission
- **WHEN** requests hit a typed integer route and an overlapping writer
- **THEN** the selected route controls admission and independent readers can overlap
- **AND** writes preserve snapshot isolation and invalid parameters never enter the handler

#### Scenario: Upstream loss
- **WHEN** one upstream stops during 10,000 concurrent requests at concurrency 50
- **THEN** each accepted request has one observed outcome and the backup takes traffic during the outage
- **AND** the recovered primary accepts traffic and no request or response body leaks across clients

#### Scenario: Flow control
- **WHEN** a slow client stops reading or a request expires
- **THEN** buffering stays within budget and cancellation releases the connection and request scope
- **AND** a subsequent request succeeds and shutdown drains accepted work within its deadline

#### Scenario: Compare providers
- **WHEN** C11 and VM issue repeated HTTP and HTTPS requests
- **THEN** connection counts, status codes, response bytes, timeout behavior and trace events match their contracts

### Requirement: Engine-independent text and data behavior
PRPL SHALL preserve complete characters in regex operations, diagnose invalid patterns, preserve numeric JSON round trips and apply consistent repetition, JSON conversion and Board key ordering rules.

#### Scenario: Compare data operations
- **WHEN** VM and native programs repeat Unicode text and match it with literals, classes, quantifiers or flags
- **THEN** lengths and matches agree without truncation and the same memory budget applies to the result

#### Scenario: Compare decoded values
- **WHEN** programs decode escaped zero characters, quoted numbers or floating point values and enumerate Board keys
- **THEN** both engines follow the documented type and ordering rules and preserve floating point values and types

### Requirement: Reliable logs and traces
PRPL SHALL emit wall-clock log times outside deterministic tests, protect reserved fields, redact sensitive nested data and retain request and error information in trace output.

#### Scenario: Trace independent requests
- **WHEN** a connection handles unrelated requests, continued traces and a failing handler
- **THEN** the observed spans retain per-request context and completion status including errors
- **AND** each completed span appears once in the documented stream schema

#### Scenario: Recover from invalid settings
- **WHEN** logging or tracing receives invalid settings or an unusable trace destination
- **THEN** an actionable error or warning is observable and repeated exports do not flood diagnostics
