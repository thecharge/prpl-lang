# Spec: PRPL v1.0.0-alpha.8.8 Audit & Hardening Requirements

## ADDED Requirements

### Requirement: Exhaustive Type-3 Clone Coverage and Explicit Metadata
`prpl graph clones` MUST scan all indexed function vectors without a silent lexical cap and MUST report `scanned_functions`, `total_functions`, and `truncated` in JSON output.

#### Scenario: Target clone beyond 2,000 alphabetically earlier functions
- **WHEN** a repository contains 2,003 indexed functions with a Type-3 clone pair sorted after index 2,000
- **THEN** `prpl graph clones --kind type3 --min-sim 0.99 --json` detects and returns the pair with `truncated: false`

### Requirement: Complete Hypergraph Task Cache Key and Fail-Closed Closures
`prpl-task` with `method: hypergraph` MUST include declared `env:` values and `Taskfile.yml` content in its cache key, and `prpl graph closure` MUST fail closed on nonexistent paths.

#### Scenario: Declared environment variable edited in Taskfile
- **WHEN** an `env:` entry changes from `alpha` to `beta` without modifying source files
- **THEN** `prpl-task` invalidates the cache, re-executes the task, and writes `beta`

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
