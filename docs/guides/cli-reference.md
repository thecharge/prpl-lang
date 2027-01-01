# PRPL CLI Reference

Which command checks a file, and which one runs it?
Try the [scan example](distributed-stages.md#stage-replay) from the checkout.

```sh
prpl check --level 3 examples/14_distributed_stage_checkpoint.prpl
prpl run --level 3 --vm examples/14_distributed_stage_checkpoint.prpl
```

The checker verifies the file. The VM runs the example locally and prints `stage_checkpoint_total=12`.

```mermaid
flowchart LR
  Source["14_distributed_stage_checkpoint.prpl"] --> Check["prpl check"]
  Check --> Pass["No errors"]
  Source --> Run["prpl run --vm"]
  Run --> Result["stage_checkpoint_total=12"]
```

Square brackets mark optional arguments. Replace each value in angle brackets with your input.

## Develop Commands

- `prpl init [--force] [dir]` — Scaffold a new runnable PRPL project with pkg.toml and tests.
- `prpl run [--vm | --backend c11|llvm] [--optimize] [--tree-shake] [--otel <mode>] [--otel-out <path>] [--level N] <file.prpl>` — Run with C11, LLVM or the reference VM.
- `prpl build <file.prpl> [--level N] [--tree-shake] [--optimize] [--target T] [--mcu M] [--backend B] [--gpu-format F] [--profile P] [--fips] [--container] [-o <out>]` — Compile native, LLVM SIMD, HDL, WASM, embedded, GPU, or OCI targets.
- `prpl fmt [--check|--stdout] [--max-depth N] <path>` — Format PRPL source in-place to canonical prpl.gbnf form.
- `prpl fix <file.prpl>` — Apply automated diagnostic fix patches.
- `prpl repl` — Start interactive stateful PRPL REPL.
- `prpl lsp` — Start stdio JSON-RPC Language Server.
- `prpl mcp [--root <dir>] [--timeout-ms <n>]` — Start read-only stdio NDJSON Model Context Protocol (MCP) server.
- `prpl dap` — Start stdio Debug Adapter Protocol (DAP) debugger.
- `prpl learn [topic]` — Interactive PRPL quick lessons with verified snippets.
- `prpl resume <checkpoint.json>` — Resume an authenticated serialized PRPL checkpoint.

## Verify Commands

- `prpl check [--json] [--level N] [--profile P] <file|directory>` — Run static type, soundness, level, and security checks.
- `prpl test [--vm] [--json] [--tier unit|integration|e2e] [--filter name] [--seed n] [--timeout-ms n] [--fuzz] [--coverage] [--ci|--update] <file|directory>` — Run @unit, @integration, and @e2e test suites.
- `prpl config [--json|--markdown] [--board <file.toml>]` — Show compiler defaults or inspect a board's peripheral declarations.
- `prpl diag [code|--json|--markdown]` — Look up a diagnostic or show the catalog.
- `prpl prove <file.prpl> [--accept-bounded]` — Check proof blocks with Z3.
- `prpl graph <index|gates|policy|fix|mutate|release-plan|clones|supply-chain|triage|propagate|fuzz-targets|fuzz-ingest|snapshot|drift|impact|affected|closure|compact-check|export-gbdt-smt|debt|ingest-receipt|cache-check|cache-record|gc|status> [--db <path>] [--json]` — Query, index, gate, policy-check, fix, mutate, and cache via the embedded SQLite hypergraph.
- `prpl mutate <file.prpl>` — Run mutation testing with E044 exclusion audit.
- `prpl quality [--gate] [--format text|json|sarif|html] [--profile standard|strict|enterprise|safety] [--semver-baseline <surface.json>] [--output <file>] [dir]` — Compute complexity, SQALE debt, duplication, architecture, supply-chain, and quality gate scorecards.
- `prpl sec [--json] [--profile P] [--cbom <out>] <file.prpl>` — Run AppSec taint, secret, crypto, CBOM, freeze, and license audit.
- `prpl otlp <port>` — Send JSON lines from stdin to a local OTLP HTTP trace receiver.
- `prpl profile [--native] [--flamegraph <out>] [--slots] [--otel <mode>] [--otel-out <path>] [--json] <file>` — Profile wall timings, allocations, slab slots, and OTel spans.
- `prpl ast [--json] <file.prpl>` — Inspect AST structure and compliance metrics.
- `prpl shake <file.prpl>` — Report reachable and pruned symbols.
- `prpl audit [--json|--sbom|--licenses|--strict] [--profile P] [--cbom <out>]` — Review packages, licenses, SBOM/CBOM, escape hatches, and security.
- `prpl spell [--check|--fix|--json] [--dict <file>] [--exclude <pattern>] [path]` — Built-in offline spell check for code, docs, and Markdown.

## Package & Tooling Commands

- `prpl doc [--readme] [--check] [file]` — Generate or drift-check E2E-verified documentation.
- `prpl sig [dir]` — Emit compact <2,000-token API and memory signature.
- `prpl lock [--check|--frozen|--upgrade|--offline]` — Resolve, verify, or upgrade prpl.lock.
- `prpl about` — Show PRPL version, author attribution, and license.
- `prpl version [--explain] [--auto] [--pre <channel>] [--set <bump>] [--json]` — Plan the next package version from public API changes.
- `prpl publish [--registry dir] [--branch b]` — Check package rules and tests before writing to a local registry.
- `prpl update <inspect|verify|install> <manifest.json> [--trust-key <key>] [--payload <file>] [--provenance <file>] [--host <host.json>] [--health-cmd <cmd>] [--json]` — Inspect or verify signed Ed25519+SLSA OTA update bundles against a pinned trust key.
- `prpl completions <bash|zsh|fish|powershell>` — Generate shell tab-completion scripts.
- `prpl help [--man]` — Show grouped help or roff man(1) page.

## Running tests

Run `prpl check .` to check the package and `prpl test .` to run the current directory's `_test.prpl` files in filename order. Pass an individual source file to select its tests, including inline tests. Each table row gets its own name. Use `--filter` with the full expanded name. Repeating a test name in one package is an error.

Both runners use tree and slab memory for each trial. A difference in output or outcome fails the suite. Run `prpl test --json .` to see case names, trials, output, faults and execution counts for each backend.

A property with `any()` runs 100 trials unless a trial fails. Repeat a failing trial with its reported `--seed`. Each trial has a 30 second limit by default. Change it with `--timeout-ms`.

A passing suite saves new snapshots. Use `--ci` to reject missing snapshots and `--update` to replace changed ones after review. The two options are mutually exclusive. Use `--coverage` for statement counts and lines missed by file. A package's `[compliance].min_coverage` applies even without the flag. Both percentage settings take whole numbers from 0 to 100.

## Checking proofs

A loop that can exceed the checked bound gives a `BOUNDED` result. The command fails unless you explicitly accept that limit with `--accept-bounded`. The flag never accepts a counterexample, an empty proof, impossible assumptions or an unknown result.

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
