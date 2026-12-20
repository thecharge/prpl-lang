# PRPL Hybrid Regex Engine Research & Architecture

This document records the research pass behind PRPL's `std/regex` engine.

## Candidate Engines Evaluated

| Engine | Worst-Case Time | Memory Bound | Binary / ABI Footprint | ReDoS Risk |
| :--- | :--- | :--- | :--- | :--- |
| PCRE2 (backtracking) | Exponential `O(2^n)` | Unbounded stack | Large C library | High |
| Hyperscan / Vectorscan | Linear `O(n)` | Scratch buffers | Heavy C++ / SIMD runtime | None |
| RE2 / Rust `regex` (hybrid) | Linear `O(n)` | Fixed DFA cache | Pure MIT Rust + ISO C11 | None |

## Chosen Architecture: 3-Tier Hybrid Engine

PRPL adopts the RE2 and Rust `regex` three-tier design across both the Rust VM and the ISO C11 runtime:

1. **Tier 1 — Literal and First-Byte Prefilter:** Pure literal patterns scan with `memchr`-style byte search. General patterns compute a 256-bit first-byte acceptance mask from the NFA start closure to skip non-matching spans.
2. **Tier 2 — Bounded-Cache Lazy DFA:** Patterns with up to 64 NFA states and no anchors use a fixed transition cache. Hot loops run one table lookup per byte with zero heap growth.
3. **Tier 3 — Guaranteed Linear-Time Thompson NFA:** Larger or anchored patterns fall back to the lockstep Thompson NFA (`O(N * M)`). Exponential backtracking is structurally impossible.

## Parity & Guarantees

- `regex.is_match`, `regex.is_match_i`, `regex.find_all`, `regex.replace`, and `regex.split` share identical semantics across VM, C11, and LLVM.
- Pathological inputs such as `(a+)+b` against 20,000 bytes complete in linear time (under 5 ms).
- Compiled pattern caching avoids repeated compilation overhead in tight loops.
