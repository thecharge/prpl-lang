## ADDED Requirements

### Requirement: Alpha language and documentation parity
The compiler SHALL preserve operator meaning across supported execution engines.
The documentation generator SHALL derive lessons from tested examples and compiler metadata.

#### Scenario: Exercise scalar and record expressions
- **WHEN** a program uses ternary choices, right-associative powers, Decimal arithmetic, record spreads or enum keys
- **THEN** supported backends agree on values and reject invalid operands with diagnostics

#### Scenario: Stream typed records
- **WHEN** a schema-checked writer emits delimited text, JSON or JSONL
- **THEN** the writer streams rows and reports an invalid row without silently changing its type

#### Scenario: Rebuild the language book
- **WHEN** a contributor changes a backtick string in a documented test
- **THEN** regeneration reflects its verified output and the book check detects stale pages

### Requirement: Indexed compound updates
The VM and native compiler SHALL evaluate each operand once and apply checked arithmetic to the original element.

#### Scenario: Update the last list element
- **GIVEN** a mutable list containing one integer with value 1
- **WHEN** a function returns index -1 and the program adds 2 in place
- **THEN** the function runs once and the element becomes 3

#### Scenario: Reject invalid updates
- **WHEN** an indexed update exceeds the signed integer range or addresses a missing element
- **THEN** the engine reports F002 or F003 respectively and a subsequent valid run succeeds

### Requirement: Interactive PRPL examples
The site SHALL execute the shipped examples locally in the browser and expose editable PRPL source.

#### Scenario: Compare typed angles across engines
- **WHEN** Hopf Loom scales radian quantities by floating-point values and converts angles to scalars
- **THEN** the VM, C11 and browser produce finite coordinates matching the scalar design
- **AND** the viewer reports frame rate and separates mesh size from peak VM allocation

#### Scenario: Keep playback after losing the GPU
- **WHEN** a physical WebGPU device is lost during Bloody Good playback
- **THEN** the CPU renderer finishes the animation without requiring a reload

#### Scenario: Replay interactive state
- **WHEN** a visitor reverses the Life replay, exports the terminal frame or rewinds the arena
- **THEN** Yesterday recovers an exact past, Event Horizon matches the terminal host and Echo Vault restores prior game state

### Requirement: Candidate evidence
Release qualification SHALL cover the full Rust increment from the previous release and the candidate's published examples.

#### Scenario: Reject stale qualification
- **WHEN** a candidate changes after verification
- **THEN** release checks require fresh evidence for that revision including mutation results, example checks and browser tests
