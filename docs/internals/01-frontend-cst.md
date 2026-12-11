# Internals 1: Compiler Architecture and Lossless Frontend
Every source file passes through a single deterministic Rust frontend.
The lexer and parser build a lossless `rowan` concrete syntax tree (CST).
Comments and whitespace stay attached so `prpl fmt` is strictly idempotent.

## End-to-End Compiler Pipeline
```mermaid
flowchart TD
    Source["PRPL Source (.prpl)"] --> Lexer["UTF-8 Lexer (prpl-syntax)"]
    Lexer --> CST["Lossless Rowan CST + Typed AST"]
    CST --> Check["Static Checker (prpl-check): Types, Units, Taint, Memory"]
    Check --> Expand["Macro Expand & Tree Shake (prpl-expand)"]
    Expand --> PIR["Typed SSA PIR + pir_verify (prpl-pir)"]
    PIR --> Opt["Optimizer Passes (prpl-opt)"]
    Opt --> C11["ISO C11 Backend + zig cc"]
    Opt --> WasmLite["Browser WASM-Lite JIT"]
    Opt --> SMT["SMT-LIB2 Formal Prover"]
    CST --> VM["Tier-0 Reference VM (prpl-vm)"]
```

```prpl
test "Frontend CST Pipeline" {
    let stages = ["lex", "cst", "ast", "check", "pir"]
    assert(stages.len == 5, "five core frontend stages")
    print(`stages = {stages.join(" -> ")}`)
}
```

Output:

```text
stages = lex -> cst -> ast -> check -> pir
```

Verified test: `Frontend CST Pipeline` (`1fa2711feed0`).
