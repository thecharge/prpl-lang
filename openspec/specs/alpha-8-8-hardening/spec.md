# Spec: PRPL v1.0.0-alpha.8.8 Audit & Hardening Requirements

## Purpose

Defines the language, optimizer, runtime, networking, hypergraph, and release-hardening invariants delivered and verified in PRPL `v1.0.0-alpha.8.8` (including the `50eedb9b` hotfix release).

## Requirements

### Requirement: Exhaustive Type-3 Clone Coverage and Explicit Metadata
`prpl graph clones` MUST scan all indexed function vectors without a silent lexical cap and MUST report `scanned_functions`, `total_functions`, and `truncated` in JSON output.

#### Scenario: Target clone beyond 2,000 alphabetically earlier functions
- **WHEN** a repository contains 2,003 indexed functions with a Type-3 clone pair sorted after index 2,000
- **THEN** `prpl graph clones --kind type3 --min-sim 0.99 --json` detects and returns the pair with `truncated: false`

### Requirement: Complete Hypergraph Task Cache Key, Transitive Script Closure, and Receipt Verification
`prpl-task` with `method: hypergraph` and `method: checksum` MUST include declared `env:` values, `Taskfile.yml` content, and transitive static script dependencies (shell and Python) in its cache key, MUST fail closed on dynamic dispatch (`eval`, dynamic command heads) and missing/tampered receipts, and `prpl graph closure` MUST fail closed on nonexistent paths.

#### Scenario: Declared environment variable or nested script edited
- **WHEN** a declared `env:` entry or a transitively sourced script changes without modifying declared top-level source files
- **THEN** `prpl-task` invalidates the cache and re-executes the task in both `checksum` and `hypergraph` modes

#### Scenario: Missing or tampered task receipt rejected
- **WHEN** `.task/receipts/<task>.json` is deleted or modified
- **THEN** `prpl-task` rejects the cache hit (`receipt_absent` / `receipt_tampered`) and re-executes the task

### Requirement: Full-Width 64-to-512-Bit Integer Literals and Diagnostics
PRPL MUST accept decimal, hex, and binary integer literals up to `u512::MAX` and `i512::MIN` across VM, C11, LLVM, and Browser WASM, and report width-accurate shift bounds.

#### Scenario: 512-bit hex and decimal literals
- **WHEN** a program declares `let x: u512 = 0x100000000000000000000000000000000`
- **THEN** VM, C11, LLVM, and Browser WASM all evaluate and print `340282366920938463463374607431768211456`

### Requirement: Flat Memory Across `mem.limit`, `yield`, and Record-List Calls
Native C11 and LLVM binaries MUST reclaim temporary arenas on `mem.limit` exit, rewind per-iteration callee scratch in `yield` loops, avoid per-round COW copies of carried lists beside `mem.limit`, and avoid per-call copies of read-only record lists.

#### Scenario: 4,000 `mem.limit` iterations beside `list.push`
- **WHEN** `push_beside_limit` runs 4,000 iterations
- **THEN** peak RSS remains bounded (< 16 MB) instead of growing to 208 MB

### Requirement: Non-Bypassable Type Refinement Contracts Across All Backends
Named refined text and record types (`check(...)`, regex, length, and cross-field relations) MUST be enforced across calls, returns, nested record construction, and raw record boundaries on VM (tree & slab), C11 (`-O0` & `-O3`), LLVM, and WASM, with raw unrefined records rejected at compile time (`E005`).

#### Scenario: Invalid refined text or record rejected at runtime or compile time
- **WHEN** a program passes invalid values to a refined `LowerName` or `Window` (`start > finish`) across call, return, or nested field boundaries
- **THEN** VM and C11 exit with `F005` (or `E005` at compile time for raw unrefined records) while valid controls succeed

### Requirement: Exhaustive PIR Optimizer Walkers and Unboxed Named Constants
All PIR walkers in `crates/prpl-opt` MUST handle every `PirStmt`/`PirExpr` variant (including `While` and `Forever`) via exhaustive `Visitor` traversal rather than silent `_ => {}` fallthroughs, and module-level named constants MUST lower into unboxed native C11 and Cranelift code.

#### Scenario: Nested mutable loop preserves inner re-initialization across all backends
- **WHEN** a nested `for r in 0..3 { let mut j = 0; for j < 2 { n += j + 1; j += 1 } }` program runs on VM, C11, and LLVM
- **THEN** all three backends print `9` identically

### Requirement: Hardened HTTP/Networking Parser and Native Ed25519 Verification
Both VM and C11 HTTP runtimes MUST reject duplicate singleton headers (such as duplicate `Authorization` returning `400 Bad Request`), enforce OWASP Top 10 / RFC 9110/9112 parser invariants, stream `http.fetch_stream` and `@stream` GET generators live, and perform native Ed25519 JWT verification in `< 200 µs`.

#### Scenario: Duplicate Authorization headers rejected with 400
- **WHEN** an HTTP client sends two `Authorization` headers to a PRPL HTTP server
- **THEN** both VM and C11 servers reject the request with `400 Bad Request`
