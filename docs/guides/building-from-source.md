# Building PRPL From Source

Build the PRPL compiler, Browser WASM IDE, and benchmark tools directly from source.

```mermaid
flowchart LR
  Repo["Git Source Tree"] --> Rust["Cargo Build (prpl CLI + Z3)"]
  Repo --> Wasm["wasm-pack (Browser IDE)"]
  Rust --> UserBin["prpl build (Static musl C11 Binary)"]
  UserBin --> JQ["prpl-jq (Static ELF)"]
  UserBin --> Grep["prpl-grep (Static ELF)"]
```

## Binary Independence & Honest Dependencies

PRPL separates the compiler host toolchain from compiled user programs.

| Artifact | Linking Model | Runtime Dependencies |
| --- | --- | --- |
| `prpl` compiler CLI | Dynamic ELF on Linux | `libc`, `libm`, `libgcc_s`, `libstdc++` (for vendored Z3) |
| `prpl build` AOT step | Shells out to C compiler | `zig cc` (preferred static musl) or `gcc` / `clang` |
| Compiled PRPL binaries | **100% static musl ELF** | **Zero shared libraries** (`ldd` reports static) |
| `prpl-jq` & `prpl-grep` | **100% static musl ELF** | **Zero shared libraries** (~165 KiB to 350 KiB) |
| Browser WASM IDE | Static `site/` files | Any modern browser with WebAssembly |

## Build Prerequisites

Install these tools before building from source.

| Tool | Minimum Version | Purpose |
| --- | --- | --- |
| Rust toolchain (`cargo`, `rustc`) | 1.88+ | Builds all 22 workspace crates |
| C++ compiler + CMake (`g++`, `cmake`) | GCC 11+ / CMake 3.20+ | Compiles vendored Z3 SMT solver |
| `zig` (recommended) or `gcc` | Zig 0.14+ | Links static musl and cross-target binaries |
| `wasm-bindgen` + `wasm32-unknown-unknown` | 0.2.100 | Builds the Browser WASM-JIT IDE |
| Python 3 + Vale (optional) | Python 3.10+ / Vale 3+ | Builds docs portal and checks prose rules |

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

Use the compiled `prpl` binary to build standalone static Linux tools.

```bash
./target/release/prpl build --level 3 benchmarks/jq_1gb/prpl_jq.prpl -o dist/prpl-jq
./target/release/prpl build --level 3 benchmarks/grep_rg/prpl_grep.prpl -o dist/prpl-grep
file dist/prpl-jq dist/prpl-grep
```

## Build the Browser WASM IDE & Docs Portal

Compile the Rust WASM bundle and generate the static GitHub Pages site.

```bash
# Run these commands from a Git checkout. Stage new public examples before building the site.
(cd web && npm ci --ignore-scripts)
rustup target add wasm32-unknown-unknown
./scripts/build_web_wasm.sh
python3 scripts/generate_web_bundle_data.py
python3 scripts/build_pages.py --check-links
```

Serve the site locally on any free port.

```bash
python3 -m http.server 8090 --directory site
```

## Build the Complete Release Package

Run the release packager to build all tarballs, SBOM, provenance, and checksums.

```bash
./scripts/package_release.sh --verify
```
