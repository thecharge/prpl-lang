## ADDED Requirements

### Requirement: Local module aliases
A use declaration SHALL accept a local alias after a backtick path for standard, workspace and installed modules.

#### Scenario: Disambiguate exports
- **WHEN** two packages export the same function and record name
- **THEN** distinct aliases resolve each public value, type and function locally
- **AND** unaliased imports keep their existing bindings and package initialization occurs once per identity

#### Scenario: Preserve permissions
- **WHEN** a caller imports a network module under another name
- **THEN** the original capability checks and locked dependency identity still apply
- **AND** granting the required permission allows a valid call without changing the import

#### Scenario: Correct an alias
- **WHEN** two local bindings collide or a caller names a private export
- **THEN** CLI, editor and browser identify the offending use and show a correction
- **AND** renaming resolves references, hover, completion and definition navigation without editing other files

### Requirement: Enumerable registered identifiers
The standard library SHALL supply enumerable country and currency codes with typed metadata and strict lookup.
All consumers SHALL use the same versioned registry snapshot.

#### Scenario: List and select a country
- **WHEN** a program lists countries and selects BG using an enum and a normalized string
- **THEN** both return the same country, its display name, alpha-2, alpha-3 and numeric code
- **AND** iteration visits every registered entry exactly once in stable order

#### Scenario: Use currency metadata
- **WHEN** a program selects EUR from the currency list
- **THEN** the record supplies its code, name, numeric code and minor units
- **AND** the API identifies missing precision and supports multiple associations without inventing a unique currency

#### Scenario: Separate shape from membership
- **WHEN** the input has valid spelling but no assigned record in the selected dataset
- **THEN** the legacy normalizer retains its behavior and strict lookup reports the unknown value
- **AND** a later valid lookup succeeds offline and enumeration agrees with the editor

### Requirement: Structured validation results
Each standard validation domain SHALL provide a typed way to inspect its data and failure details.
Only finite domains SHALL offer exhaustive enumeration.

#### Scenario: Inspect parsed data
- **WHEN** a reader validates a phone number, IBAN, email, UUID, URL, IP address or semantic version
- **THEN** the documented result exposes relevant normalized components and typed errors
- **AND** each domain includes complete, malformed, boundary and recovery examples

#### Scenario: Verify every advertised member
- **WHEN** a generator encounters an unavailable validator or an unverified claim about compliance
- **THEN** generation fails with the offending member and target
- **AND** verified implementations and corrected scope descriptions restore generation

### Requirement: Civil and elapsed time
The time library SHALL distinguish instants, local dates and times, zoned values and durations.
It SHALL support explicit parse and format patterns, calendar operations and precise conversions.

#### Scenario: Reformat and reverse
- **WHEN** an instant at noon plus five minutes UTC on 15 January 2026 is rendered in Europe/Sofia
- **THEN** the selected pattern yields `15/01/2026 14:05 +02:00` and parsing recovers the original instant

#### Scenario: Cross a clock transition
- **WHEN** a program adds one calendar day and separately adds 24 elapsed hours across a daylight-saving transition
- **THEN** the calendar result preserves the requested local time where valid and the elapsed result preserves duration
- **AND** gaps and repeated times need documented disambiguation

#### Scenario: Handle invalid input
- **WHEN** a date, pattern, offset, zone, precision or duration lies outside its supported domain
- **THEN** conversion reports the failing part without silently rolling over or truncating
- **AND** a leap-day round trip succeeds after correction and legacy millisecond functions still work

### Requirement: Host time and configured NTP
The default wall clock SHALL use host time without network traffic.
A configured clock SHALL read the host first and query only the configured NTP endpoint with network permission.

#### Scenario: Run offline
- **WHEN** a project has no NTP setting
- **THEN** a wall-clock read uses host time without DNS or socket activity
- **AND** imports, formatting, monotonic reads and compilation send no network-time requests

#### Scenario: Use a configured server
- **WHEN** a deterministic loopback server returns a valid sample at a known offset
- **THEN** the caller observes the host sample, selected time, source, offset, delay and quality
- **AND** the operating system clock and monotonic timer remain unchanged by the API

#### Scenario: Handle unavailable time
- **WHEN** the query lacks permission, expires, receives an invalid reply or runs on an unsupported target
- **THEN** the result distinguishes failure from synchronization and exposes host availability
- **AND** denied calls never contact the endpoint and bounded retries release sockets
- **AND** a later valid sample succeeds without a process restart

### Requirement: Explain import cycles and unresolved packages
The loader SHALL reject unresolved and undeclared packages and every production import cycle. E013 SHALL report a shortest cycle, each original import site, its uses and ranked, applicable repairs. Editor diagnostics and JSON SHALL retain the complete path. Tests SHALL compile separately from production exports.

#### Scenario: Import through a test
- **WHEN** only a test of A imports B and B imports the production A
- **THEN** the test can run and importing A does not expose its tests
- **AND** moving the test import into production A fails with E013

#### Scenario: Find the smallest safe change
- **WHEN** several packages form a cycle with a proven unused import
- **THEN** the diagnostic offers removing it before larger changes
- **AND** a suggested move must not reintroduce a dependency path back to the cycle

### Requirement: Effective package permissions
Every package consumer SHALL validate manifests before execution, enforce declared export boundaries and restrict a dependency to the intersection of its own authority and applicable importer grants.

#### Scenario: Check a shared dependency
- **WHEN** two import paths apply different restrictions to a dependency
- **THEN** changing discovery order cannot grant a forbidden operation
- **AND** pipeline and direct call forms are subject to the same decision

#### Scenario: Recover from invalid input
- **WHEN** a manifest is invalid or a caller references a private declaration
- **THEN** the diagnostic identifies the responsible source using E050 or E002 respectively
- **AND** correcting the relevant manifest or interface restores ordinary execution

### Requirement: Effective workspace and package settings
PRPL SHALL validate all supported settings consistently, diagnose unsupported settings, honor declared entries and use one workspace lock and the stricter applicable policy.

#### Scenario: Build from a workspace member
- **WHEN** the workspace uses member patterns, inherited dependencies and stricter limits
- **THEN** root and member commands resolve the same sources and settings, verify hashes of all workspace members and external dependencies, and return E033 after a source edit until the root lock is refreshed or the original source restored
- **AND** a relocated executable preserves its configured memory budget

#### Scenario: Determine release compatibility offline
- **WHEN** the public interface changes relative to the last local registry release
- **THEN** version recommendations and publication compatibility checks agree on the impact
