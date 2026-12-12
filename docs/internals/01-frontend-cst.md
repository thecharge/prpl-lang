# Internals 1: Lossless CST Frontend and Static Checker
Every PRPL file flows through one deterministic Rust frontend (`prpl-syntax` and `prpl-check`).
The parser produces a lossless `rowan` concrete syntax tree so comments and spacing survive formatting.
Static passes check types, units, memory regions, capabilities, taint flows, and compliance before lowering.

```mermaid
flowchart TD
    Source["PRPL Source (.prpl)"] --> Lexer["UTF-8 Lexer (prpl-syntax)"]
    Lexer --> CST["Lossless Rowan CST + Typed AST"]
    CST --> Check["Static Checker (prpl-check): Types, Units, Taint, Memory"]
    Check --> Expand["Macro Expand & Tree Shake (prpl-expand)"]
    Expand --> PIR["Typed SSA PIR + pir_verify (prpl-pir)"]
    PIR --> Opt["Optimizer Passes (prpl-opt)"]
    Opt --> C11["ISO C11 Backend + gcc/zig"]
    Opt --> WasmLite["Browser WASM-Lite JIT"]
    Opt --> SMT["Vendored Z3 SMT-LIB2 Prover"]
    CST --> VM["Tier-0 Reference VM (prpl-vm)"]
```

```prpl
test "Frontend CST Pipeline" {
    let stages = ["lex", "cst", "ast", "check", "pir"]
    assert(stages.len == 5, "five core frontend stages")
    let joined = stages.join(" -> ")
    print("stages = {joined}")
}
```

Output:

```text
stages = lex -> cst -> ast -> check -> pir
```

Verified test: `Frontend CST Pipeline` (`b3b7023fb495`).
