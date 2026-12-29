# Specification: Rich Primitive And Temporal Types

## Purpose

Define the rich primitive and temporal types requirements for PRPL.

## Requirements

### Requirement: Unified high-fidelity type representation
The compiler SHALL use a single canonical type representation across type checking, PIR lowering, code generation, diagnostics, and LSP so that scalar widths, signedness, refinement bounds, optionality, unions, enums, array shapes, physical units, and container types are preserved end-to-end without collapsing to `unknown`.

#### Scenario: Preserved type fidelity across checker, PIR, and LSP
- **WHEN** a program declares `type Port = u16(1, 65535)` and `let dims: f32[1536] = ...`
- **THEN** the type checker, PIR, C11/WASM backends, diagnostics, and LSP hover all report the exact width, bounds, and array shape without erasing them to `int` or `unknown`

### Requirement: Complete width- and sign-checked numeric types (`i8`–`i256`, `u8`–`u256`, `f16`–`f128`) and Decimal
The language SHALL provide distinct signed integers (`i8`, `i16`, `i32`, `i64`, `i128`, `i256`, with `int` as `i64`), unsigned integers (`u8`, `u16`, `u32`, `u64`, `u128`, `u256`, `usize`), IEEE-754 floats (`f16`, `bf16`, `f32`, `f64`, `f128`, with `float` as `f64`), and fixed-point `Decimal` (`dec`) with checked default arithmetic, explicit wrapping/saturating operations, and explicit widening/narrowing conversions.

#### Scenario: Signed, unsigned, and 128/256-bit width enforcement
- **WHEN** a program assigns `-1` to a `u8`, overflows `u8(255) + u8(1)`, or performs 128-bit/256-bit integer and `f128` arithmetic
- **THEN** the compiler rejects static out-of-range literals at check time, runtime checked arithmetic traps with `F002` unless wrapping/saturating ops are called, and `i128`/`u128`/`i256`/`u256`/`f128` compute with exact full precision identically in VM and C11 without heap allocation

#### Scenario: Exact Decimal financial arithmetic
- **WHEN** a program computes `Decimal.parse("0.10") + Decimal.parse("0.20") == Decimal.parse("0.30")`
- **THEN** both VM and native C11 evaluate the comparison to `true` with zero floating-point drift and zero heap allocation outside the active arena

### Requirement: Physical unit SI prefixes and accurate C11 quantity runtime
The compiler and C11 runtime SHALL support SI unit prefixes and derived unit equivalences (`km` ↔ `m`, `ms` ↔ `s`, `N` ↔ `kg*m/s^2`), native C11 `+`/`-` unit arithmetic, and accurate unit parsing without silently misparsing multi-character units.

#### Scenario: C11 quantity parsing and arithmetic parity
- **WHEN** a program evaluates `6.0<m> + 2.0<m>` and parses `"150 ms"` in both VM and native C11
- **THEN** `6.0<m> + 2.0<m>` yields `8.0<m>` and `"150 ms"` parses as milliseconds (`s` scaled by `1e-3`), never as `m * s`

### Requirement: First-class temporal types in `std/time`
The standard library SHALL provide `std/time` with distinct types `Instant` (monotonic clock), `Duration` (typed nanosecond intervals), `Timestamp` (UTC Unix epoch nanoseconds), `Date`, `Time`, and `DateTime` supporting RFC 3339 / ISO 8601 parsing and zero-allocation arena formatting.

#### Scenario: Clock domain separation prevents epoch mixing
- **WHEN** a program attempts to subtract `fs.modified_at(path)` (`Timestamp`) from `time.Instant.now()` (`Instant`)
- **THEN** the type checker rejects the expression with a clear type mismatch diagnostic explaining monotonic vs wall-clock domains

#### Scenario: RFC 3339 round-trip and calendar arithmetic
- **WHEN** a program parses `"2026-12-20T01:30:00Z"` as a `DateTime`, adds `Duration.from_hours(2)`, and formats it as RFC 3339
- **THEN** both VM and native C11 produce `"2026-12-20T03:30:00Z"` with zero heap leaks after arena reset

### Requirement: First-class `bytes`, `char`, `TextBuilder`, format specifiers, and capability-free in-memory regex
The language SHALL provide first-class `bytes` (`Bytes`/`ByteSlice`), `char` (Unicode scalar), arena-backed `TextBuilder`/`ByteBuf`, string interpolation format specifiers (`{x:.2}`, `{n:x}`, width/padding), full Unicode case-folding parity in C11, and pure in-memory `std/regex` matching (`Regex`, captures, `replace`, `split`) without requiring `fs:read`.

#### Scenario: Pure in-memory regex without filesystem capability
- **WHEN** a program with `[capabilities] fs = false` calls `regex.is_match("^[a-z]+$", "prpl")` or `regex.replace(...)`
- **THEN** compilation and execution succeed across VM and C11 without triggering an `E015` filesystem capability error

#### Scenario: Binary I/O and formatting with `bytes` and format specifiers
- **WHEN** a program hashes a `bytes` slice with `crc32` and formats `"{val:.2} (0x{code:04x})"`
- **THEN** both VM and C11 accept `bytes` directly without `int[]` conversion and produce identical formatted output

### Requirement: Wired stdlib collections and built-in ISO/standard domain types
The compiler, VM, and C11 runtime SHALL wire `std/map` (`Map<K, V>`), `std/set` (`Set<T>`), `std/buf` (`Buf<T>`, `ByteBuf`), `std/once` (`Once<T>`), and `std/pool` (`Pool<T>`) end-to-end in `catalog.rs` and documentation, and SHALL provide a researched suite of built-in, arena-validated ISO and industry-standard domain types (`Email`, `E164`, `PostalAddress`/`Address`, `CountryCode`, `LanguageTag`, `Currency`, `Money`, `Iban`, `Bic`, `Uuid`, `Ulid`, `Url`/`Uri`, `IpAddr`/`Ipv4`/`Ipv6`/`Cidr`, `MacAddr`, `Hostname`, `SemVer`, `MimeType`, `Json`) while preserving full support for custom user-defined refined types.

#### Scenario: End-to-end `Map`, `Set`, and built-in ISO standard type validation
- **WHEN** a program uses `std/map`, `std/set`, `Email`, `E164`, `PostalAddress`, `Currency`, `Money`, `Iban`, and `Uuid` with valid and invalid inputs
- **THEN** valid operations execute identically in VM and C11 with zero-allocation arena validation, invalid ISO inputs fail with structured `ValidationError`, and unknown member names are rejected statically at check time

### Requirement: High-fidelity type explanations, LSP hover, and diagnostics
LSP hover and compiler diagnostics SHALL provide accurate, rich explanations of every primitive type (width, range, arena layout, zero-GC semantics, example), stdlib module member, user declaration with `///` docstrings, half-open refinement bounds, exact array shapes, anonymous record fields, and both `expected` and `actual` types on mismatches.

#### Scenario: Accurate LSP hover without substring collisions
- **WHEN** a user hovers over `int`, `Timestamp`, a local binding `id: u64`, or a stdlib member `map.get`
- **THEN** `prpl-lsp` returns the exact structured type documentation, memory/arena semantics, and signature—never an unrelated `kb.json` page matched by substring

#### Scenario: Complete expected and actual type rendering in diagnostics
- **WHEN** a function declared to return `int(1, _)` returns `{ a: u64, b: text }`
- **THEN** the diagnostic displays both the expected half-open bound `int(1, _)` and the actual anonymous record shape `{ a: u64, b: text }`
