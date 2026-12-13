# Honest Language Comparison: PRPL vs. Production Languages

This guide compares PRPL `v1.0.0-alpha.3` honestly against Rust, Go, Zig, Python, and TypeScript.

```mermaid
flowchart LR
  Ease["Python / TS Ergonomics"] --> PRPL["PRPL v1.0.0-alpha.3"]
  Speed["C / Rust / Zig Speed & Zero GC"] --> PRPL
  Verify["Built-in Z3 Proofs, Units & Budgets"] --> PRPL
```

## End-to-End Capability Matrix

| Capability | PRPL v1.0.0-alpha.3 | Rust | Go | Zig | Python | TypeScript |
| --- | --- | --- | --- | --- | --- | --- |
| Memory model | Zero-GC scoped arenas + `mem.limit` | Ownership / borrow checker | Tracing GC | Manual allocators | Refcount + GC | V8 GC |
| Static user binary size | ~56–170 KiB (static musl) | ~400 KiB–5 MB | ~2–10 MB | ~20–200 KiB | Runtime required | Runtime required |
| Compile speed (warm) | ~19 ms (Unison CAS) | Seconds–minutes | Fast (~0.3–2 s) | Fast (~0.2–2 s) | Interpreted | Fast (tsc/esbuild) |
| Physical units at compile time | **Built-in** (`10<m> / 2<s>`) | Crate (`uom`) | None | Comptime lib | Runtime lib | None |
| SMT formal proofs (`prove`) | **Built-in** (vendored Z3) | External (`kani`) | None | None | External | None |
| Taint & secret checks (`E035`) | **Built-in** | External | External | None | External | External |
| Built-in OTel `@span` & `@stage` | **Built-in** | External crates | External SDK | External | External SDK | External SDK |
| Built-in spell check & mutation | **Built-in** (`spell`, `mutate`) | External tools | External tools | External | External | External |
| ReDoS-safe SIMD `std/regex` | **Built-in** (Thompson NFA) | `regex` crate | `regexp` stdlib | Third-party | Backtracking `re` | Backtracking `RegExp` |
| Ecosystem maturity | **Alpha (v1.0.0-alpha.3)** | Huge (crates.io) | Huge | Growing | Massive (PyPI) | Massive (npm) |

## Measured Benchmark Highlights (Host Hardware)

- **1.00 GiB NDJSON (`14 MB` cap)**: PRPL runs at **1.28 MB RSS** and **366+ MB/s**. `jq -s` dies with OOM (`exit 137`).
- **`prpl-grep` binary size**: `prpl-grep` builds a **165 KiB** static musl binary. That is **31x smaller** than `ripgrep` (5.01 MiB).
- **`prpl-grep` speed and RAM**: It scans `-F` at **5.9 GB/s** and `-i` at **5.1 GB/s**. Peak RSS stays at **0.50 MB** (`ripgrep` mmaps 134 MB).
- **ReDoS safety**: `prpl-grep` finishes `(a+)+b` in **1.7 ms**. Python `re` stalls for **69.5 seconds** on the same file.

## Where PRPL Wins Today

- One toolchain replaces linter, formatter, spell checker, mutation tester, profiler, packager, and OTel tracer.
- Hard `mem.limit(14<MB>)` caps and scoped arena resets prevent silent memory leaks and OOM kills.
- Progressive levels (`--level 1`, `2`, `3`) let you prototype like Python and harden like Rust.

## Honest Alpha Gaps (What Still Needs Work)

PRPL `v1.0.0-alpha.3` is an early alpha release. Review these real limits before production adoption.

- **Compiler runtime deps**: User binaries are 100% static musl. `prpl` itself links `libstdc++` for Z3 and calls `zig cc` or `gcc`.
- **Public package registry**: Private Git, HTTPS registries, and workspaces work today. A public package registry is still in progress.
- **MCU vendor linking**: `--mcu` outputs verified freestanding ARM and RISC-V `.o` files. Link them with vendor startup code (`pico-sdk`, `STM32Cube`, `ESP-IDF`).
- **GPU host dispatch**: `--backend gpu` emits validated SPIR-V, PTX, and WGSL kernels. Vulkan, CUDA, and WebGPU host wrappers arrive in beta.
- **Step-through debugger**: Full LSP hover, completion, diagnostics, and spell fixes ship today. DWARF and DAP step debugging arrive in beta.
- **Regex backreferences**: `std/regex` uses a linear-time Thompson NFA. It omits PCRE backreferences (`\1`) and lookaround to prevent ReDoS.
