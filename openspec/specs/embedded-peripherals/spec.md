# Specification: Embedded Peripherals

## Purpose

Define the embedded peripherals requirements for PRPL.

## Requirements

### Requirement: Board-aware peripheral library
The toolchain SHALL provide typed peripheral operations with explicit board capabilities, exclusive ownership, bounded storage and observable failures.

#### Scenario: Claim a resource
- **WHEN** a program selects a pin, bus or timer already reserved by another driver or the board
- **THEN** the diagnostic names both owners and identifies a supported alternative where available
- **AND** releasing a valid handle allows reuse without stale interrupt delivery

#### Scenario: Recover from a device error
- **WHEN** a read times out, a bus rejects a transfer or a bounded receive buffer fills
- **THEN** the caller receives the cause and transferred count within the declared deadline
- **AND** a later valid operation succeeds without growing memory or silently dropping samples

#### Scenario: Read a register
- **WHEN** a program supplies a seven-bit target address and a register prefix
- **THEN** the controller writes the prefix and repeats START before reading
- **AND** a refusal ends the transaction while arbitration loss leaves the competing controller in control

#### Scenario: Finish an SPI transfer
- **WHEN** a selected target stops responding
- **THEN** the adapter releases chip select and reports partial bytes and any separate cleanup failure
- **AND** a controller identity probe requires a complete response and successful release before it can match

#### Scenario: Serve a controller
- **WHEN** a controller supplies the target address and direction
- **THEN** an I²C target ignores other addresses and stops stretching at the configured deadline
- **AND** an SPI target separates transactions at chip-select edges and reports a short or long exchange

#### Scenario: Recover ownership after DMA
- **WHEN** a caller cancels an active transfer or reports completion
- **THEN** the CPU regains access only after the driver confirms quiescence and completes cache maintenance
- **AND** an earlier token cannot release a replacement transfer

#### Scenario: Drain a UART receive ring
- **WHEN** the producer wraps while the parser cannot accept more bytes
- **THEN** the consumer reports overwritten bytes and preserves unread bytes that still fit
- **AND** it reports idle once after draining each burst

#### Scenario: Cancel queued interrupts
- **WHEN** a single foreground owner cancels a subscription with events pending
- **THEN** pending events cannot reach the replacement handler and the old producer token fails
- **AND** a full queue refuses new events and counts overruns without wrapping

#### Scenario: Write across flash pages
- **WHEN** a caller supplies a byte span within a reserved QSPI partition
- **THEN** the adapter checks every affected page before programming and never crosses a page in one operation
- **AND** a later refusal reports the confirmed prefix without claiming an atomic multi-page write

#### Scenario: Read across sectors
- **WHEN** a requested SDMMC span crosses a sector boundary
- **THEN** each operation reads one full sector and delivers only the requested portion in order
- **AND** invalid spans fail before access while a short read leaves a known prefix

#### Scenario: Recover a setting across a reset
- **WHEN** a single writer loses power while replacing a committed setting
- **THEN** a fresh reader recovers the prior value until the replacement commits in a separate erase unit
- **AND** unreadable storage and conflicting generations prevent writes
- **AND** a later valid update can reuse the interrupted slot

#### Scenario: Diagnose a restart
- **WHEN** a test watchdog expires or a board adapter reports a brownout
- **THEN** the next boot records its cause while retaining the previous complete boot record
- **AND** a timed wake reports elapsed time and retained data independently of a reboot

#### Scenario: Operate the sampling console
- **WHEN** a host sends a binary period command in fragments
- **THEN** the device acknowledges a complete valid command with the effective period
- **AND** invalid, oversized and timed out requests preserve the prior setting

### Requirement: ESP32-C61-DevKitC-1
The ESP32-C61 target SHALL carry its own verified board revision, module limits, startup and peripheral definitions.

#### Scenario: Discover a bridge
- **WHEN** the host sees a USB to UART bridge without a confirmed board revision
- **THEN** discovery reports the bridge and unresolved board identity
- **AND** passive discovery leaves the serial port, reset lines and flash untouched

#### Scenario: Build the selected board
- **WHEN** a user builds the telemetry example against a verified C61 profile
- **THEN** the image, startup, partition layout, memory map and console pins agree with the selected module
- **AND** an incompatible C6 profile, reserved pin or oversized image produces a diagnostic

#### Scenario: Verify physical operation
- **WHEN** a user authorizes the hardware test on an identified board
- **THEN** the run links the firmware digest to reset output, sequenced UART frames and a verified host command
- **AND** timing, memory, lost frames and recovery are measured separately from simulation

### Requirement: Measurable embedded example
The embedded project SHALL expose a reproducible host replay and distinct device results in Examples and Performance.

#### Scenario: Use a capture
- **WHEN** a reader replays a recorded serial stream without hardware
- **THEN** the same parser and numeric transformations reproduce its checksum and gap count
- **AND** replay cannot qualify a driver, hardware timing or physical board execution

#### Scenario: Separate stream gaps from restarts
- **WHEN** a receiver resumes a stream after a disconnect
- **THEN** the first valid frame with the same boot ID continues the sequence including rollover
- **AND** a different boot ID starts a fresh sequence while corrupt or duplicate packets contribute no sample

### Requirement: Board selection and port validation
Embedded builds SHALL resolve board files with the same precedence as editor services and reject invalid declarations before emission.

#### Scenario: An explicit board fails
- **WHEN** a selected board is missing, invalid or incompatible with a requested MCU
- **THEN** the compiler reports the failing choice without substituting a parent board or a default processor
- **AND** fixing the selection restores the expected architecture

#### Scenario: Match the hardware interface
- **WHEN** a board declares CAN FD on a classic controller or USB host on a fixed serial interface
- **THEN** the board check identifies the unsupported role and stops before emission
- **AND** valid declarations expose their signals and rates in editor services

#### Scenario: Supply the driver header
- **WHEN** an embedded object needs a companion header
- **THEN** the compiler reports a header write failure or path collision and a corrected build emits both files

### Requirement: CAN and CAN FD
PRPL SHALL distinguish classical CAN, CAN FD and external controllers with explicit frame and bus failure semantics.

#### Scenario: Validate a frame
- **WHEN** a producer supplies a standard or extended identifier, mode flags and data length
- **THEN** valid sizes round-trip through the correct data length code
- **AND** invalid identifiers, illegal remote requests and unrepresentable payloads fail without truncation

#### Scenario: Observe the controller
- **WHEN** a controller reports bus-off or the receive queue fills
- **THEN** the application observes the cause, counters and recovery state without silently losing a frame

### Requirement: USB roles and classes
PRPL SHALL distinguish serial debug functions, programmable device endpoints, host controllers and board-specific role switching.

#### Scenario: Parse a transfer
- **WHEN** a caller supplies setup bytes, endpoint addresses or a descriptor stream
- **THEN** the portable library checks length, direction, reserved bits and descriptor bounds before access
- **AND** a valid transfer still parses after rejected input

#### Scenario: Remove a device
- **WHEN** a connected device disappears with transfers pending
- **THEN** host and device tests account for every cancellation and buffer release before re-enumeration

#### Scenario: Assign full-speed composite endpoints
- **WHEN** a single configuration contains multiple interfaces at default settings with bulk or interrupt endpoints
- **THEN** each endpoint address has one interface owner and the direction is part of the address
- **AND** duplicate interfaces, endpoint zero, conflicting addresses and truncated descriptors prevent the entire assignment

#### Scenario: Finish a control transfer
- **WHEN** a host sends SET_ADDRESS
- **THEN** the old address remains active until the status acknowledgment
- **AND** a replacement setup or bus reset invalidates earlier completions

#### Scenario: Suppress duplicate HID input
- **WHEN** a caller supplies a single-packet input report and an idle interval
- **THEN** a changed report or an expired finite interval allows a transfer
- **AND** an unacknowledged transfer cannot advance the last delivered value or restart the interval
- **AND** an incorrect report ID or size fails before the driver receives data

### Requirement: Peripheral coverage by target
PRPL SHALL track each capability separately for silicon, board routing, driver, compilation and physical evidence.

#### Scenario: Report availability
- **WHEN** a user compares serial, analog, timing, storage, audio, network, display and DMA functions across boards
- **THEN** each supported function names its tested target, fixture, limits and last result
- **AND** absent or unverified hardware cannot receive a successful driver status
