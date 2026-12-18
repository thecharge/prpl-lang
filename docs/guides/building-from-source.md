# Building PRPL From Source

Build the PRPL compiler, Browser WASM IDE, and benchmark tools directly from source.

```mermaid
flowchart LR
  Repo["Git Source Tree"] --> Rust["Cargo Build (prpl CLI + Z3)"]
  Repo --> Wasm["Cargo and wasm-bindgen (Browser IDE)"]
  Rust --> UserBin["prpl build (C11)"]
  UserBin --> JQ["prpl-jq (Static ELF)"]
  UserBin --> Grep["prpl-grep (Static ELF)"]
```

## Which tools do I need?

PRPL separates the compiler host toolchain from compiled user programs.

| Artifact | Linking Model | Runtime Dependencies |
| --- | --- | --- |
| `prpl` compiler CLI | Dynamic ELF on Linux | `libc`, `libm`, `libgcc_s`, `libstdc++` (for vendored Z3) |
| `prpl build` AOT step | Shells out to C compiler | `zig cc` (preferred static musl) or `gcc` / `clang` |
| Compiled Linux programs | Static musl with Zig | Host GCC or Clang can produce binaries that need shared libraries. |
| `prpl-jq` & `prpl-grep` | **100% static musl ELF** | **Zero shared libraries** (~165 KiB to 350 KiB) |
| Browser WASM IDE | Static `site/` files | Any modern browser with WebAssembly |

## Build Prerequisites

Install these tools before building from source.

| Tool | Minimum Version | Purpose |
| --- | --- | --- |
| Rust toolchain (`cargo`, `rustc`) | 1.88+ | Builds the compiler workspace |
| C++ compiler + CMake (`g++`, `cmake`) | GCC 11+ / CMake 3.20+ | Compiles vendored Z3 SMT solver |
| `zig` (recommended) or `gcc` | Zig 0.14+ | Links static musl and cross-target binaries |
| `wasm-bindgen` + `wasm32-unknown-unknown` | 0.2.100 | Builds the Browser WASM-JIT IDE |
| Python 3 + Vale | Python 3.11+ / Vale 3+ | Builds docs portal and checks prose rules |

## Build the `prpl` Compiler

Clone the repository and compile the release CLI binary.

```bash
git clone https://github.com/thecharge/prpl-lang.git
cd prpl-lang
cargo build --release -p prpl-cli
./target/release/prpl --version
./target/release/prpl about
```

Verify the full test suite and compiler lints.

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Build Static Tools (`prpl-jq` & `prpl-grep`)

Install Zig for static Linux binaries. Run these commands from the repository root.

```bash
mkdir -p dist
./target/release/prpl build --level 3 benchmarks/jq_1gb/prpl_jq.prpl -o dist/prpl-jq
./target/release/prpl build --level 3 benchmarks/grep_rg/prpl_grep.prpl -o dist/prpl-grep
file dist/prpl-jq dist/prpl-grep
```

## Build the Browser WASM IDE & Docs Portal

Install Node.js and npm first. Run these commands from the repository root.

```bash
(cd web && npm ci --ignore-scripts)
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.100
./scripts/build_web_wasm.sh
```

Serve the site locally on any free port.

```bash
python3 -m http.server 8090 --directory site
```

## Build the Complete Release Package

From a clean checkout, build the archives, software inventory, provenance, and checksums.
Choose an empty output directory to keep the verified files.

```bash
./scripts/package_release.sh --verify dist/source-build
```
