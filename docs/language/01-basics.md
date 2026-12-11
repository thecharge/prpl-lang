# Chapter 1: Getting Started and CLI
PRPL is a strictly typed, zero-GC compiled language under the MIT license.
Every program runs on the reference VM or compiles to native code.

## How the Toolchain Works
```mermaid
flowchart LR
    Src["PRPL Source (.prpl)"] --> Parse["prpl check / fmt"]
    Parse --> VM["prpl run (Tier-0 VM)"]
    Parse --> Build["prpl build (Native C11)"]
    Parse --> Test["prpl test / mutate / doc"]
    Parse --> Wasm["Browser WASM IDE"]
```

## Essential CLI Commands
| Command | Purpose |
| --- | --- |
| `prpl run file.prpl` | Execute a PRPL file on the Tier-0 VM |
| `prpl build file.prpl -o out` | Compile a standalone native binary via C11 |
| `prpl check file.prpl` | Run static type, unit, taint, and memory checks |
| `prpl fix file.prpl` | Apply safe compiler patches automatically |
| `prpl fmt file.prpl` | Format code to canonical `prpl.gbnf` style |
| `prpl test file.prpl` | Run tests across both memory backends |
| `prpl mutate file.prpl` | Run built-in AST mutation testing |
| `prpl doc --check` | Verify generated docs match passing E2E tests |
| `prpl lsp` | Start the JSON-RPC Language Server |

## Local Build and Preview
```bash
cargo build -p prpl-cli
./target/debug/prpl run prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/01_adults.prpl
./scripts/dev_pages.sh --port 8081
```

## Your First Verified Program
Run any file with `prpl run` or test it directly in the Browser IDE.

```prpl
test "Getting Started and CLI" {
    let mut sum = 0
    for i in 1..6 {
        sum += square(i)
    }
    assert(sum == 55, "sum of squares 1..5 is 55")
    print("sum = {sum}")
}
```

Output:

```text
sum = 55
```

Verified test: `Getting Started and CLI` (`72a334fd4518`).
