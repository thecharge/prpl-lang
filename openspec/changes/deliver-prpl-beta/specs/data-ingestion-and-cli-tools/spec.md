## ADDED Requirements

### Requirement: Strict RFC 8259 JSON decoding and required-field enforcement in native C11 (`Gap 25`)
`crates/prpl-backend-c11/c_src/std_data.c` and typed JSON `as` cast lowering (`emit_val_ext.rs`, `rt_ops.c`) SHALL match `prpl-vm` and RFC 8259 strictly:
- Decode all `\uXXXX` escapes including UTF-16 surrogate pairs (`\uD83D\uDE42` → `🙂`) in both string values AND object keys (`{"\u0073":"checkout"}`).
- Reject trailing non-whitespace characters after a root JSON value (`{"s":"checkout"}x`).
- Reject missing required record fields on typed `as` casts instead of stringifying missing values to `"null"`.

#### Scenario: Escaped JSON corpus, surrogates, trailing garbage, and missing fields match oracle (`B20b`, `B21b`)
- **WHEN** the 100,000-row escaped corpus (`check\u006fut`) and reduced cast probes (`\u006f`, `\ud83d\ude42`, `{"\u0073":"checkout"}`, `{"s":"checkout"}x`, `{}` cast to `{ s: text }`) execute on VM and native C11
- **THEN** both engines return exact `8,324` matches / `5,190,985` sum on the escaped corpus, decode surrogates and escaped keys identically, and reject trailing tokens and missing required fields identically.

### Requirement: Arbitrary-length NDJSON stream framing beyond 262,145 bytes (`Gap 25`)
`crates/prpl-backend-c11/c_src/rt_ops.c` (`read_lines`/`read_chunks`) and `benchmarks/jq_1gb/prpl_jq.prpl` SHALL preserve complete NDJSON record boundaries across 256 KiB chunk reads (including records of `262,146`, `524,288`, and `1,048,576` bytes, and final lines without trailing newline) without splitting records into silently dropped invalid fragments.

#### Scenario: Oversized NDJSON rows > 256 KiB preserve exact match and sum totals (`B20b`, `B21b`)
- **WHEN** NDJSON inputs containing records of `262,146`, `524,288`, and `1,048,576` bytes and a final line without `\n` pass through the compiled scanner
- **THEN** zero records are silently fragmented or dropped, matching the independent Python/Go/jq oracle (`2` matches / `502` sum on the boundary fixture) with exact reject counts on intentionally malformed rows.

### Requirement: Strict `prpl-jq` error handling and unsupported-filter rejection (`Gap 08`)
`examples/prpl_jq/main.prpl` SHALL exit non-zero (matching `jq` exit code `5` on malformed/truncated JSON) instead of returning exit `0` with empty output, and SHALL reject unsupported filter expressions (such as arithmetic `.x + 1` or alternative operator `.missing // "n/a"` if not yet implemented, OR implement them faithfully) rather than silently returning `null` with exit `0`.

#### Scenario: Malformed JSON and filter expressions match `jq` or fail explicitly (`B21a`)
- **WHEN** `prpl-jq` runs on malformed/truncated JSON and on `.x + 1` / `.missing // "n/a"` / compound filters
- **THEN** malformed JSON exits non-zero with diagnostic output, implemented filters match `jq` stdout bytes identically, and any unsupported filter fails non-zero clearly without fabricating `null`.

### Requirement: Honest, artifact-bound benchmark reporting (`Gap 14`)
All benchmark harnesses and `site/benchmarks.html` SHALL:
- Remove the hardcoded `22,000 ms` fake Rust build time in `benchmarks/grep_rg/run_benchmark.sh` and measure actual peer build/run commands transparently.
- Reconcile binary-size claims to exact measured byte counts of identified executables (`SHA-256` recorded per artifact).
- Correct the 14 MiB cgroup v2 `jq` comparison framing (acknowledging that streaming `jq 1.7` also completes under `--memory=14m --memory-swap=14m` without OOM, while presenting the verified 3.57 s vs 12.86 s throughput and memory numbers alongside exact output-byte parity).
- Publish timings ONLY for workloads whose outputs match the independent oracle.

#### Scenario: Benchmark reports bind every figure to tested binary hashes and matched outputs (`B21a`, `B21b`)
- **WHEN** `benchmarks/grep_rg/`, `benchmarks/jq_1gb/`, and `benchmarks/levenshtein/` regenerate reports from the release candidate
- **THEN** zero hardcoded peer timings remain, every reported number links to a candidate binary SHA-256 and reproducible command, and all 14 MiB cgroup runs (`77,807` matches, `34,235,025` total on the pinned 1 GiB corpus) verify exact output equality and `oom_kill = 0`.

### Requirement: Typed file round trips across six formats

PRPL SHALL support reading, validating and writing CSV, PSV, TSV, JSONL, JSON and YAML using ordinary PRPL record and list types. Delimited input SHALL preserve quoted separators, quotes and embedded newlines. Invalid documents, inconsistent row widths and invalid required fields SHALL produce errors observable by the program.

#### Scenario: Author records and read them back by schema

- **WHEN** a program serializes typed rows, writes a file, reads it back and validates the contents against the original schema
- **THEN** the CLI and IDE return the same field values and report invalid input through the language error path.
