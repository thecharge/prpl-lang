# PRPL CLI Reference

The `prpl` command provides one unified CLI for every stage of development.
Commands fall into three groups: Develop, Verify, and Package & Tooling.

```mermaid
flowchart LR
  Dev["Develop: init / run / build / repl / fmt / lsp"] --> Ver["Verify: check / test / mutate / prove / sec / spell / profile"]
  Ver --> Pkg["Package: lock / audit / publish / resume / about"]
```

## Develop Commands

| Command | Usage | Purpose |
| :--- | :--- | :--- |
| `init` | `prpl init [--force] [dir]` | Scaffold a new PRPL package with `pkg.toml` and `main.prpl` |
| `run` | `prpl run [--vm] [--tree-shake] [--optimize] [--otel <mode>] [--otel-out <path>] [--level N] <file>` | Compile and run natively, or run on the Tier-0 VM |
| `build` | `prpl build [--tree-shake] [--optimize] [--target T] [--mcu M] [--backend B] <file> -o <out>` | Build native, cross-OS, WASM, MCU, GPU, or OCI artifacts |
| `repl` | `prpl repl` | Launch the interactive Cranelift JIT REPL (`:type`, `:env`, `:ast`, `:load`) |
| `check` | `prpl check [--json] <file>` | Run type, unit, taint, memory, capability, and compliance checks |
| `fix` | `prpl fix <file>` | Apply safe automated compiler patches to source code |
| `fmt` | `prpl fmt [--check\|--stdout] <file>` | Format source code in place to canonical style |
| `lsp` | `prpl lsp` | Start the JSON-RPC Language Server with spell quick-fixes and docs |
| `learn` | `prpl learn [topic]` | Open interactive lessons (`basics`, `errors`, `parallel`, `memory`, `proofs`) |

Use `--tree-shake` to remove unreachable declarations after checking the whole package.
Use `--optimize` for compiled execution. Both flags are optional.

## Verify Commands

| Command | Usage | Purpose |
| :--- | :--- | :--- |
| `test` | `prpl test [--tier T] [--coverage] <file>` | Run unit, integration, and end-to-end tests |
| `mutate` | `prpl mutate <file>` | Run built-in AST mutation testing to verify test strength |
| `prove` | `prpl prove <file>` | Verify `prove` blocks mathematically with vendored Z3 |
| `sec` | `prpl sec <file>` | Scan for taint flows, secrets (`E035`), weak crypto, and hatches |
| `spell` | `prpl spell [--check\|--fix\|--json\|--dict F\|--exclude P] <path>` | Offline spell check with custom dictionaries and exclusions |
| `profile` | `prpl profile [--native] [--flamegraph <out.folded>] [--json] <file>` | Measure wall time, OS peak RSS, and per-function allocations |
| `shake` | `prpl shake <file>` | Analyze reachable functions and report dead code |
| `ast` | `prpl ast <file>` | Emit structured JSON AST metadata for tooling |
| `doc` | `prpl doc [--readme] [--check] <file>` | Generate verified documentation from passing `@doc` tests |

## Package and Tooling Commands

| Command | Usage | Purpose |
| :--- | :--- | :--- |
| `audit` | `prpl audit [--strict\|--licenses\|--sbom\|--json]` | Audit lockfile hashes, licenses, vulnerabilities, and secrets |
| `lock` | `prpl lock [--check\|--frozen\|--upgrade]` | Generate or verify exact SHA-256 digests in `prpl.lock` |
| `version` | `prpl version [--auto]` | Compute SemVer bumps from the typed public API surface |
| `publish` | `prpl publish [--registry dir] [--branch b]` | Bundle `artifact.tar.gz` and transitive CycloneDX SBOM |
| `resume` | `prpl resume <checkpoint.json>` | Verify SHA-256 integrity and resume a saved `@stage` checkpoint |
| `about` | `prpl about` | Print version, author (`PRPL by Radoslav Sandov`), and MIT license |
| `sig` | `prpl sig [dir]` | Print canonical public API signatures for a package |
| `completions` | `prpl completions <bash\|zsh\|fish\|powershell>` | Generate shell tab-completion scripts |
| `help` | `prpl help [--man]` | Show grouped workflow help or the full `man(1)` page |

## Multi-Target Build Examples

```bash
# Native stripped static musl executable (Unison CAS cached)
prpl build examples/01_hello.prpl -o ./hello

# Cross-OS targets (Windows, macOS, Linux ARM64, FreeBSD, OpenBSD)
prpl build --target windows-x86_64 examples/01_hello.prpl -o ./hello.exe
prpl build --target macos-aarch64 examples/01_hello.prpl -o ./hello-mac

# Bare-metal microcontrollers (RP2040, STM32F4/H7, ESP32-C3/C6, CH32V003/V307)
prpl build --mcu rp2040 examples/embedded_mcu/rp2040_pid_controller.prpl -o ./rp2040.o

# Multi-kernel GPU compute (SPIR-V, PTX, WGSL)
prpl build --backend gpu --gpu-format wgsl examples/27_gpu_multi_kernel.prpl -o ./kernels.wgsl

# Standalone WebAssembly WASI module and rootless OCI bundle
prpl build --target wasm32-wasip1 examples/16_wasm_target.prpl -o ./app.wasm
prpl build --container examples/18_rootless_container/main.prpl -o ./oci_out
```

## VS Code Language Server Setup

Link the included zero-dependency extension into VS Code.
It launches `prpl lsp` over standard input and output.

```bash
ln -s "$PWD/editors/vscode-prpl" "$HOME/.vscode/extensions/prpl-lang-1.0.0-alpha.3"
```

Reload VS Code and open any `.prpl` source file.
The extension finds `target/release/prpl`, `target/debug/prpl`, or `prpl` on `PATH`.
Set `"prpl.serverPath"` in VS Code settings to pin a custom binary path.

## Exit Codes

| Code | Meaning |
| :--- | :--- |
| `0` | Success |
| `1` | Program `exit`, failed check, or failed test |
| `2` | Runtime fault (`F001`–`F009`, such as overflow or memory limit) |
| `3` | Compile error or invalid CLI usage |
| `4` | Internal toolchain error |
