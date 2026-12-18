# PRPL CLI Reference

The `prpl` command provides one unified CLI for every stage of development.
Commands fall into three groups: Develop, Verify, and Package & Tooling.

```mermaid
flowchart LR
  Dev["Develop: init / run / build / repl / fmt / lsp"] --> Ver["Verify: check / test / mutate / prove / sec / spell / profile"]
  Ver --> Pkg["Package: lock / audit / publish / resume / about"]
```

Square brackets mark optional arguments. Replace each value in angle brackets with your input.

## Develop Commands

- `prpl init [--force] [dir]` — Scaffold a new runnable PRPL project with pkg.toml and tests.
- `prpl run [--vm] [--optimize] [--tree-shake] [--otel <mode>] [--otel-out <path>] [--level N] <file.prpl>` — Run natively (C11) or on the Tier-0 reference VM.
- `prpl build <file.prpl> [--level N] [--tree-shake] [--optimize] [--target T] [--mcu M] [--backend B] [--gpu-format F] [--container] [-o <out>]` — Compile native, LLVM SIMD, WASM, embedded, GPU, or OCI targets.
- `prpl fmt [--check|--stdout] [--max-depth N] <path>` — Format PRPL source in-place to canonical prpl.gbnf form.
- `prpl fix <file.prpl>` — Apply automated diagnostic fix patches.
- `prpl repl` — Start interactive stateful PRPL REPL.
- `prpl lsp` — Start stdio JSON-RPC Language Server.
- `prpl dap` — Start stdio Debug Adapter Protocol (DAP) debugger.
- `prpl learn [topic]` — Interactive PRPL quick lessons with verified snippets.
- `prpl resume <checkpoint.json>` — Resume an authenticated serialized PRPL checkpoint.

## Verify Commands

- `prpl check [--json] [--level N] <file>` — Run static type, soundness, level, and security checks.
- `prpl test [--vm] [--tier unit|integration|e2e] [--fuzz] [--coverage] [--update] <file>` — Run @unit, @integration, and @e2e test suites.
- `prpl config [--json|--markdown]` — Show compiler configuration and default settings.
- `prpl diag [code|--json|--markdown]` — Look up a diagnostic or show the catalog.
- `prpl prove <file.prpl>` — Check prove blocks with the built-in Z3 solver.
- `prpl mutate <file.prpl>` — Run mutation testing with E044 exclusion audit.
- `prpl sec <file.prpl>` — Run AppSec taint, secret, crypto, freeze, and license audit.
- `prpl profile [--native] [--flamegraph <out>] [--slots] [--otel <mode>] [--otel-out <path>] [--json] <file>` — Profile wall timings, allocations, slab slots, and OTel spans.
- `prpl ast [--json] <file.prpl>` — Inspect AST structure and compliance metrics.
- `prpl shake <file.prpl>` — Report reachable and pruned symbols.
- `prpl audit [--json|--sbom|--licenses|--strict]` — Review packages, licenses, SBOM, escape hatches, and security.
- `prpl spell [--check|--fix|--json] [--dict <file>] [--exclude <pattern>] [path]` — Built-in offline spell check for code, docs, and Markdown.

## Package & Tooling Commands

- `prpl doc [--readme] [--check] [file]` — Generate or drift-check E2E-verified documentation.
- `prpl sig [dir]` — Emit compact <2,000-token API and memory signature.
- `prpl lock [--check|--frozen|--upgrade|--offline]` — Resolve, verify, or upgrade prpl.lock.
- `prpl about` — Show PRPL version, author attribution, and license.
- `prpl version [--explain] [--auto] [--pre <channel>] [--set <bump>] [--json]` — Plan the next package version from public API changes.
- `prpl publish [--registry dir] [--branch b]` — Check package rules and tests before writing to a local registry.
- `prpl completions <bash|zsh|fish|powershell>` — Generate shell tab-completion scripts.
- `prpl help [--man]` — Show grouped help or roff man(1) page.

## Choose option values

Use levels 1, 2, or 3. Use `off`, `file`, or `stream` for telemetry.
Select `unit`, `integration`, or `e2e` with `--tier`. A spelling mistake stops the command before any tests run.
Use `--` to separate program arguments from compiler options when running a program.

Use `--auto` for the default version plan. Add `--explain` to see why the version changes.
Choose `patch`, `minor`, or `major` with `--set`. Use `--pre alpha` for a prerelease.
An invalid channel stops the command. The compiler never substitutes a stable version for an invalid channel.

## Multi-Target Build Examples

```bash
# Build a native executable
prpl build examples/01_hello.prpl -o ./hello

# Cross-OS targets (Windows, macOS, Linux ARM64, FreeBSD, OpenBSD)
prpl build --target windows-x86_64 examples/01_hello.prpl -o ./hello.exe
prpl build --target macos-aarch64 examples/01_hello.prpl -o ./hello-mac

# Bare-metal microcontrollers (RP2040, STM32F4/H7, ESP32-C3/C6, CH32V003/V307)
prpl build --mcu rp2040 examples/embedded_mcu/rp2040_pid_controller.prpl -o ./rp2040.o

# Multi-kernel GPU compute (SPIR-V, PTX, WGSL)
prpl build --level 3 --backend gpu --gpu-format wgsl examples/27_gpu_multi_kernel.prpl -o ./kernels.wgsl

# Standalone WebAssembly WASI module and rootless OCI bundle
prpl build --target wasm32-wasip1 examples/16_wasm_target.prpl -o ./app.wasm
prpl build --container examples/18_rootless_container/main.prpl -o ./oci_out
```

## VS Code Language Server Setup

Link the included zero-dependency extension into VS Code.
It launches `prpl lsp` over standard input and output.

```bash
ln -s "$PWD/editors/vscode-prpl" "$HOME/.vscode/extensions/prpl-lang"
```

Reload VS Code and open any `.prpl` source file.
The extension searches absolute PATH entries outside the workspace.
Set `"prpl.serverPath"` in VS Code user settings to pin a custom binary path.

## Exit Codes

| Code | Meaning |
| :--- | :--- |
| `0` | Success |
| `1` | Program `exit`, failed check, or failed test |
| `2` | Runtime fault (`F001`–`F009`, such as overflow or memory limit) |
| `3` | Compile error or invalid CLI usage |
| `4` | Internal toolchain error |
