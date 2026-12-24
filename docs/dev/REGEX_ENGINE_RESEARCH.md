# Regular expressions in PRPL

The runtime compiles patterns to Thompson instructions. The VM, hosted C and
WebAssembly engines read one Unicode scalar per character transition.
They report byte offsets into the original UTF-8. A combining mark counts
as its own scalar. This distinction follows the terminology in
[Unicode Technical Standard 18](https://www.unicode.org/reports/tr18/).

## Matching rules

- Select the first start and the longest match at that start. A zero-width
  match advances the next search by one scalar without deleting that scalar
  from replacement or split output. An empty match at the end stops the search.
- Dot excludes a newline in ordinary matching. Bracket ranges use scalar order.
  Anchors also recognize line boundaries. `\w` uses ASCII letters, digits and
  underscore. `\b` and `\B` compare word membership on either side. The
  [RE2 syntax reference](https://github.com/google/re2/wiki/Syntax)
  describes the ASCII convention used for these predicates.
- `(?i)` turns on case folding, `(?-i)` turns it off and
  `(?i:...)` limits it to a group. Equivalence uses a single-scalar upper
  then lower mapping, leaving unmappable expansions unchanged. `ß` can match
  `ẞ` and cannot consume two letters. The ASCII shorthand classes stay ASCII.
- An invalid pattern raises `F010` at the call line before a file is opened.
  Numeric repetition must fit the state budget. The compiler allows 2,048
  instructions including the accepting state and 64 nested groups. Independent
  file patterns share a 32-pattern limit. Fixed file searches treat syntax
  as literal and use ASCII folding when ignoring case.

## Shared rules and implementation

`crates/prpl-constants/src/regex.rs` and `crates/prpl-constants/src/lib.rs` supply both runtimes.
The C generator in `crates/prpl-backend-c11/build.rs` emits the same
escape, shorthand and case data used by Rust. The
Rust compiler (`crates/prpl-stdlib/src/regex_engine/parser.rs`) and
C compiler (`crates/prpl-backend-c11/c_src/std_regex_engine.c`)
remain separate to keep native programs independent of a Rust runtime.

The VM (`crates/prpl-stdlib/src/regex_engine.rs`) and
C matcher (`crates/prpl-backend-c11/c_src/regex_match.c`) process
active instructions in order of start position. The first visit to a
state at a given position dominates later visits. This is the thread
deduplication approach described in
[Regular Expression Matching, the Virtual Machine Approach](https://swtch.com/~rsc/regexp/regexp2.html).
One search processes at most the instruction set at each scalar boundary,
plus class membership checks. A sequence of searches can revisit suffixes
when finding all matches. Measure that workload separately.

The VM caches transitions for ASCII boolean searches with at most 64
instructions and no position assertions. Native workers can share cached
immutable programs while keeping their own frontier. Only a span query
needs start offsets. Literal byte searches bypass general matching where
folding cannot create a missed match. For example, the Kelvin sign can
match `k` and long s can match `s`.

## Evidence

Run `tests/hooks/test_regex_parity.py` with the compiler path for Unicode,
file searches, bounds, invalid syntax, provider behavior and recovery.
`benchmarks/regex_cache/README.md` covers
concurrent use, eviction, retained storage and sanitizers.
`benchmarks/grep_rg/search_times.py` checks stdout,
stderr and status for each sample before recording medians. Keep the
workload, binary hashes and competing load with any quoted timings.
