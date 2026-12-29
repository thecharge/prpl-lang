# Specification: Hybrid Regex And Memory Hardening

## Purpose

Define the hybrid regex and memory hardening requirements for PRPL.

## Requirements

### Requirement: Researched hybrid SIMD-prefiltered lazy-DFA and linear-time NFA regex engine
Following a documented architecture and benchmark research pass (comparing RE2/Rust `regex`, Hyperscan/Vectorscan SIMD, and PCRE2 tradeoffs), `std/regex` and `prpl-grep` SHALL implement a hybrid regex engine combining SIMD literal/prefix prefiltering (`memchr`/Teddy), a bounded-cache lazy DFA for common linear scans, and a linear-time Thompson-NFA/PikeVM fallback for captures and complex alternations, guaranteeing `O(n)` worst-case runtime (zero ReDoS), precompiled `Regex` handles, `replace`/`split`, and capability-free pure in-memory matching.

#### Scenario: Regex alternation and capture performance without ReDoS
- **WHEN** `prpl-grep` or a PRPL program runs literal, `-i`, alternation, and pathological backtracking patterns
- **THEN** execution stays strictly linear in input length with zero catastrophic backtracking, precompiled `Regex` objects avoid per-call recompilation, and in-memory matching succeeds with `[capabilities] fs = false`

### Requirement: Full end-to-end memory subsystem hardening and sanitizer cleanliness
The runtime SHALL enforce `Tree`, `Slab`, `Fixed-Slab`, `Ring`, `Board`, and scoped arena invariants end-to-end—including pre-allocation `mem.limit` charging, slab eviction before reload, bounded tree retained pages, `pkg.toml`/`cluster.toml` contract enforcement across all CLI commands, real observed owner counts in `prpl profile`, WASM linear-memory freelist reuse on rewind, and zero leaks or UBs under ASan, LSan, UBSan, and TSan.

#### Scenario: All memory engines pass sanitizer and pre-allocation limit checks
- **WHEN** workloads run across `Tree`, `Slab`, `Fixed-Slab`, `Ring`, `Board`, and WASM with `mem.limit` and sanitizer instrumentation
- **THEN** oversized allocations fail deterministically with `MemoryError` before host commit, `prpl profile` reports real observed allocations, WASM linear memory stays flat across 100 resets, and sanitizers report zero leaks or races
