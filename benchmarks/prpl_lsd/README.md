# `prpl-lsd` 3-Way Same-Surface Benchmark (`PRPL prpl-lsd` vs `Rust lsd` vs `Blood blsd`)

Reproducible **100% same-surface 3-way benchmark** comparing native PRPL (`examples/prpl_lsd/`) with **Rust `lsd 1.2.0`**, **Blood `blsd 0.1.0`**, and GNU `/bin/ls`.
All runs execute on the same Linux x86_64 host and directory trees.

> **Same-Host Verification (`measured_same_host`):** All four binaries (`prpl-lsd` C11, `prpl-lsd-llvm`, `Rust lsd 1.2.0`, `Blood blsd 0.1.0`) ran natively on Linux x86_64 (`kernel 6.17.0-1033-oem`). `prpl-lsd` uses native `std/fs` (`fs.list_names`, `fs.list_entries`, `fs.stat_entry`) and `os.stdout_write`. It spawns zero subprocesses, verified under empty `PATH=""`.

## Reproduce

```bash
bash benchmarks/prpl_lsd/run.sh
```

Outputs:
- `benchmarks/prpl_lsd/receipt.json` — structured metrics for `site/benchmarks.html`
- `benchmarks/prpl_lsd/otel_trace.jsonl` — real captured OpenTelemetry `@span` trace (`prpl_lsd_run`, `lsd_scan`, `lsd_sort`, `lsd_render`)

## Code Footprint, Compile Time & Binary Size (Linux x86_64)

| Implementation | Language | Source LoC (non-test / total) | Compile Time | Binary Size | Provenance |
| --- | --- | ---: | ---: | ---: | --- |
| **`prpl-lsd` (C11 `--optimize`)** | PRPL Level 3 | **2,427 / 2,624** | **9.97 s** (4.5× faster than Rust) | **943,968 B** (922 KiB, 3.8× smaller than Rust) | `measured_same_host` |
| **`prpl-lsd` (LLVM `--optimize`)** | PRPL Level 3 | 2,427 / 2,624 | 13.70 s | 1,033,984 B (1,010 KiB) | `measured_same_host` |
| **`blsd 0.1.0`** | Blood 0.0.22 | 3,029 / 3,416 | 2.81 s | 836,736 B (817 KiB) | `measured_same_host` |
| **`lsd 1.2.0`** | Rust (`cargo 1.101.0`) | — | 44.54 s | 3,585,624 B (3.42 MiB) | `measured_same_host` |

## Same-Surface 3-Way Runtime & Peak RSS (Linux x86_64, Median of 9 Runs, 2 Warmups)

| Workload | `prpl-lsd` C11 | `prpl-lsd` LLVM | `Rust lsd 1.2.0` | `Blood blsd 0.1.0` | GNU `/bin/ls` |
| --- | ---: | ---: | ---: | ---: | ---: |
| **1,000 files `-1` (piped)** | **1.95 ms · 672 KiB** · 512,821/s | **1.92 ms** · 2,780 KiB | 9.00 ms · 4,452 KiB | 1.90 ms · 2,608 KiB | 2.38 ms · 3,096 KiB |
| **1,000 files `-la` (piped)** | 15.44 ms · 6,440 KiB · 64,896/s | 15.53 ms · 8,832 KiB | 12.20 ms · 5,464 KiB | 4.86 ms · 2,968 KiB | 6.65 ms · 3,080 KiB |
| **1,000 files `--grid -w 100`** | **1.64 ms · 1,056 KiB** · 609,756/s | 2.22 ms · 2,872 KiB | 9.07 ms · 4,428 KiB | 1.87 ms · 2,516 KiB | 2.54 ms · 3,044 KiB |
| **2,000-file broad `--tree --depth 2`** | **3.94 ms · 1,952 KiB** · 520,305/s | **3.64 ms** · 3,732 KiB | 17.70 ms · 5,424 KiB | 2.33 ms · 2,548 KiB | 2.56 ms (`-R`) · 2,532 KiB |
| **PRPL repo `crates/` (`--tree --depth 2`)** | **1.95 ms · 800 KiB** | **1.64 ms** · 2,684 KiB | 2.65 ms · 4,020 KiB | 1.43 ms · 2,392 KiB | 1.40 ms (`-la`) · 2,968 KiB |

### Highlights
- **Zero-stat `fs.list_names` + single-buffer `os.stdout_write`:** `1k -1` drops **5.6×** (`10.92 ms → 1.92 ms` LLVM / `1.95 ms` C11), `1k --grid` drops **7.6×** (`12.53 ms → 1.64 ms`), and `2k --tree` drops **6.2×** (`22.69 ms → 3.64 ms`).
- **Fastest on `1k --grid`:** **`1.64 ms`** beats `blsd` (`1.87 ms`), GNU `ls` (`2.54 ms`), and Rust `lsd` (`9.07 ms`). On `1k -1`, **`1.92 ms`** beats GNU `ls` (`2.38 ms`) and Rust `lsd` (`9.00 ms`) while matching `blsd` (`1.90 ms`).
- **Low peak RSS (`672 KiB` on `1k -1`):** Uses **3.9× less memory** than `blsd` (`2,608 KiB`) and **6.6× less** than Rust `lsd` (`4,452 KiB`). Runs with `mem.limit(256<MB>)` arena bounds.
- **Smaller codebase:** Uses **19.9% fewer non-test LoC** than `blsd` (`2,427` vs `3,029` LoC). Includes Level 3 types and OTel spans.

## Real OpenTelemetry Span Capture (`benchmarks/prpl_lsd/otel_trace.jsonl`)

Captured via `prpl run --backend c11 --otel file --otel-out benchmarks/prpl_lsd/otel_trace.jsonl --level 3 examples/prpl_lsd/main.prpl -- -la --color never --icon never examples/prpl_lsd`:

| Span | Duration | Peak RSS | Arena Resets | Status |
| --- | ---: | ---: | ---: | --- |
| `program` | 0.88 ms | 1,245,184 B (1.19 MiB) | 428 | `ok` |
| `prpl_lsd_run` | 0.81 ms | 1,245,184 B | 427 | `ok` |
| `lsd_scan` (native `fs.list_entries`) | 202.0 µs | 1,089,536 B | 103 | `ok` |
| `lsd_render` | 100.3 µs | 1,232,896 B | 427 | `ok` |
| `lsd_sort` (native `sort.argsort`) | 18.6 µs | 1,089,536 B | 103 | `ok` |
