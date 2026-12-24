## ADDED Requirements

### Requirement: Hosted builds and installation
The distribution SHALL provide tested packages for Linux x86-64, Linux Arm64, macOS Arm64 and Windows x86-64.

#### Scenario: Build on a clean host
- **WHEN** a user installs the target archive offline
- **THEN** the CLI, grep and jq execute the published fixtures on the named OS
- **AND** a hello program builds and prints its expected message

#### Scenario: Preserve prior output
- **WHEN** compilation or package verification fails
- **THEN** the last valid executable survives with no empty replacement
- **AND** repairing the input produces the expected native format

### Requirement: Firmware by board
Each published MCU preset SHALL have a board definition, startup code, link map, memory limits and labeled execution evidence.

#### Scenario: Link a board image
- **WHEN** a firmware example builds for its selected board
- **THEN** reset and interrupt vectors resolve with allowed support symbols only
- **AND** flash and RAM include the fixed slab, stack and telemetry

#### Scenario: Reject oversubscription
- **WHEN** a CH32V003 image exceeds the selected board's RAM
- **THEN** the linker reports the offending sections and budget
- **AND** a corrected image fits and produces the expected checksum at its verified execution tier

#### Scenario: Distinguish physical results
- **WHEN** only an object, linked image or emulation exists
- **THEN** the site shows exactly that evidence and leaves physical status unverified

### Requirement: CPU instruction dispatch
The compiler SHALL preserve a portable baseline and select optimized instructions only on supported CPUs.

#### Scenario: Vector edges
- **WHEN** a kernel processes zero, one, odd and misaligned lengths near each lane boundary
- **THEN** its values, exceptional behavior and bounds match the frozen scalar contract
- **AND** a timing claim links to actual vector instructions in that kernel

#### Scenario: Unavailable ISA
- **WHEN** a requested extension is unavailable
- **THEN** explicit selection reports the reason and automatic selection records the executed baseline

### Requirement: Accelerator execution
The GPU runtime SHALL support explicit CUDA and HIP execution and accurately identify every fallback.

#### Scenario: Verify the artifact
- **WHEN** a kernel compiles for a selected device
- **THEN** reported format, entry, architecture, ABI and version match its emitted bytes
- **AND** stale or incompatible artifacts fail before launch

#### Scenario: Execute on NVIDIA and AMD
- **WHEN** an eligible device runs an uneven SAXPY batch
- **THEN** a synchronized result agrees with the independent CPU reference
- **AND** the receipt records device, driver, launch, transfers, queue wait and execution

#### Scenario: Recover from failure
- **WHEN** a device is missing, allocation fails or a launch fails
- **THEN** explicit device selection reports failure and frees owned resources
- **AND** automatic fallback names the actual provider and a later valid operation succeeds

### Requirement: Bounded embedded shared stack
The compiler SHALL share stack space among eligible tasks, store suspended continuations independently and report a fixed target-specific worst-case stack requirement including permitted interrupt and preemption chains.

#### Scenario: Schedule two tasks and a preempting interrupt
- **WHEN** a bounded multi-task program is linked
- **THEN** the reported bound covers all reachable active frame chains, context saves, alignment and interrupts
- **AND** the linker reservation and measured high-water mark agree with the bound and sequential tasks reuse space

#### Scenario: Refuse an unsupported bound
- **WHEN** unbounded recursion, unknown frame use, dynamic stack allocation, unbounded nesting or insufficient memory prevents a fixed plan
- **THEN** the compiler diagnoses the cause and emits no falsely bounded image
- **AND** a corrected program produces a verifiable bound
