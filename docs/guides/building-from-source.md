# Building PRPL From Source

Which build makes the command-line tools?
Cargo builds the compiler. The release script uses that compiler to build three Linux tools.

```mermaid
flowchart LR
  Repo["PRPL checkout"] --> Rust["Cargo builds prpl"]
  Rust --> JQ["prpl build --level 3 examples/prpl_jq/main.prpl"]
  JQ --> Json["prpl-jq"]
  Rust --> Grep["prpl build --level 3 benchmarks/grep_rg/prpl_grep.prpl"]
  Grep --> Search["prpl-grep"]
  Rust --> Task["prpl build --level 3 examples/prpl_task/main.prpl"]
  Task --> Runner["prpl-task"]
```

## Which tools do I need?

PRPL separates the compiler host toolchain from compiled user programs.

| Artifact | Linking Model | Runtime Dependencies |
| --- | --- | --- |
| `prpl` compiler CLI | Dynamic ELF on Linux | `libc`, `libm`, `libgcc_s`, `libstdc++` (for vendored Z3) |
| `prpl build` AOT step | Shells out to C compiler | `zig cc` (preferred static musl) or `gcc` / `clang` |
| Compiled Linux programs | Static musl with Zig | Host GCC or Clang can produce binaries that need shared libraries. |
| `prpl-jq`, `prpl-grep` and `prpl-task` | **100% static musl ELF** | **Zero shared libraries** |
| Browser WASM IDE | Static `site/` files | Any modern browser with WebAssembly |

## Build Prerequisites

Install these tools before building from source.

| Tool | Minimum Version | Purpose |
| --- | --- | --- |
| Rust toolchain (`cargo`, `rustc`) | 1.88+ | Builds the compiler workspace |
| C++ compiler + CMake (`g++`, `cmake`) | GCC 11+ / CMake 3.20+ | Compiles vendored Z3 SMT solver |
| `zig` (recommended) or `gcc` | Zig 0.14+ | Links static musl and cross-target binaries |
| `wasm-bindgen` + `wasm32-unknown-unknown` | 0.2.100 | Builds the Browser WASM IDE |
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

## Build Static Tools (`prpl-jq`, `prpl-grep` and `prpl-task`)

Install Zig for static Linux binaries. Run these commands from the repository root.

```bash
mkdir -p dist
./target/release/prpl build --level 3 examples/prpl_jq/main.prpl -o dist/prpl-jq
./target/release/prpl build --level 3 benchmarks/grep_rg/prpl_grep.prpl -o dist/prpl-grep
./target/release/prpl build --level 3 examples/prpl_task/main.prpl -o dist/prpl-task
file dist/prpl-jq dist/prpl-grep dist/prpl-task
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

Open `http://localhost:8090/ide/` and choose a project.
Test checks the selected language level. Each test trial runs on both tree and slab memory.
The browser reports a failure if results differ or a backend never runs.
Coverage and mutation reports say “not measured” when there are no statements or mutants to count.
The browser keeps edits while you switch projects in the same page. Reloading clears those edits.
Share copies the current file and language level. Other project files and arguments stay in the browser.

Run `node web/test_web.mjs` to check the rebuilt compiler, version, backend counts and level selection.
Run `node web/test_ide_panes.mjs` to exercise the generated site in Chromium.

## Build the Complete Release Package

From a clean checkout, build the archives, software inventory, provenance, and checksums.
Choose an empty output directory to keep the verified files.

```bash
./scripts/package_release.sh --verify dist/source-build
```
