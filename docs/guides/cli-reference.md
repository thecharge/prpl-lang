# PRPL CLI Reference

The `prpl` command provides one unified binary for every stage of development.
Commands fall into three workflow groups: Develop, Verify, and Package & Tooling.

## Develop Commands

| Command | Usage | Purpose |
| :--- | :--- | :--- |
| `init` | `prpl init [--force] [dir]` | Scaffold a new PRPL package with `pkg.toml` and `main.prpl` |
| `run` | `prpl run [--vm] [--otel] [--level N] <file>` | Compile and run natively, or run on the Tier-0 VM |
| `build` | `prpl build [--target T] [--container] <file> -o <out>` | Build native, WASM, embedded, GPU, or OCI container artifacts |
| `repl` | `prpl repl` | Launch the interactive Cranelift JIT read-eval-print loop |
| `check` | `prpl check [--json] <file>` | Run type, unit, taint, memory, capability, and license checks |
| `fix` | `prpl fix <file>` | Apply safe automated compiler patches to source code |
| `fmt` | `prpl fmt [--check\|--stdout] <file>` | Format source code in place to canonical style |
| `lsp` | `prpl lsp` | Start the JSON-RPC Language Server with embedded docs |
| `learn` | `prpl learn [topic]` | Open interactive lessons (`basics`, `types`, `errors`, `memory`, `proofs`) |

## Verify Commands

| Command | Usage | Purpose |
| :--- | :--- | :--- |
| `test` | `prpl test [--tier T] [--coverage] <file>` | Run unit, integration, and end-to-end tests |
| `mutate` | `prpl mutate <file>` | Run built-in AST mutation testing to verify test strength |
| `prove` | `prpl prove <file>` | Verify `prove` blocks mathematically with the bundled Z3 solver |
| `sec` | `prpl sec <file>` | Scan for taint flows, hardcoded secrets, weak crypto, and hatches |
| `profile` | `prpl profile <file>` | Inspect peak memory usage, region watermarks, and call counts |
| `shake` | `prpl shake <file>` | Analyze reachable functions and report dead code |
| `ast` | `prpl ast <file>` | Emit structured JSON AST metadata for tooling |
| `doc` | `prpl doc [--readme] [--check] <file>` | Generate verified documentation from passing `@doc` tests |

## Package and Tooling Commands

| Command | Usage | Purpose |
| :--- | :--- | :--- |
| `resume` | `prpl resume <checkpoint.json>` | Verify SHA-256 integrity and resume a saved `@stage` checkpoint |
| `lock` | `prpl lock [--check\|--upgrade]` | Generate or verify exact SHA-256 digests in `prpl.lock` |
| `version` | `prpl version [--auto]` | Compute or verify SemVer bumps from the typed API surface |
| `publish` | `prpl publish [--registry dir] [--branch b]` | Check git cleanliness, licenses, and tests before publishing |
| `completions` | `prpl completions <bash\|zsh\|fish\|powershell>` | Generate shell tab-completion scripts |
| `help` | `prpl help [--man]` | Show grouped workflow help or the full `man(1)` page |

## Multi-Target Build Examples

```bash
# Native stripped executable (default C11 + zig/gcc)
prpl build examples/01_hello.prpl -o ./hello

# Standalone WebAssembly WASI module
prpl build --target wasm32-wasip1 examples/16_wasm_target.prpl -o ./app.wasm

# Embedded Cortex-M4 no_std binary
prpl build --target cortex-m4 examples/17_embedded_no_std.prpl -o ./firmware.elf

# Rootless OCI container bundle
prpl build --container examples/18_rootless_container/main.prpl -o ./oci_out
```

## Exit Codes

| Code | Meaning |
| :--- | :--- |
| `0` | Success |
| `1` | Program `exit`, failed check, or failed test |
| `2` | Runtime fault (`F001`–`F009`, such as overflow or memory limit) |
| `3` | Compile error or invalid CLI usage |
| `4` | Internal toolchain error |
