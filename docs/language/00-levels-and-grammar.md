# Language Levels (`--level 0/1/2/3`) and Core Grammar
PRPL uses progressive levels so simple scripts stay lightweight while systems code gets strict safety checks.
Set `level = 1`, `2`, or `3` in `pkg.toml`, or pass `--level N` to `prpl check`, `prpl run`, `prpl test`, or `prpl build`.
## What Each Level Enables and Checks
| Level | Profile | What It Enables | What It Checks |
| :--- | :--- | :--- | :--- |
| `--level 0` | Prototype | Relaxed prototyping and quick scripts | Syntax and type checks without strict compliance gates |
| `--level 1` | Script (default) | `let`, `mut`, `fn`, `type`, `enum`, `if ... is`, `or`, `test`, core `std/*` | Blocks Level 2/3 features with `E030` |
| `--level 2` | App | `export`, generics, `yield`, `defer`, `cap`, `prove`, `std/mem`, `Ring`, `Board` | Enforces `[compliance]` metrics (`E017`) and blocks Level 3 (`E030`) |
| `--level 3` | System | `@gpu`, `std/gpu`, `std/pool`, `extern fn`, `@stage`, `@checkpoint`, `@pack`/`@align`/`@pin` | Enforces mutation audits (`E018`) requiring `@allow_mutation(...)` |

Using a higher-level feature in a lower-level package reports `E030` with the exact level needed.
## Core Grammar Cheat Sheet
PRPL has 27 reserved keywords, zero semicolons, and one canonical format (`tests/grammar/prpl.gbnf`).
See the full [Language Reference](../PRPL-Syntax.md) for every operator and precedence rule.
```text
program    := (use | type | enum | fn | extern | test | prove | stmt)*
binding    := "let" ["mut"] IDENT [":" type_expr] "=" expr
function   := ["export"] "fn" IDENT "(" params ")" [":" ["yield"] type_expr] "{" stmt* "}"
schema     := "type" IDENT ["<" tparams ">"] "=" type_expr
variant    := "enum" IDENT "{" (IDENT ["(" types ")"])+ "}"
recovery   := expr "or" (expr | "return" [expr] | "skip" | "exit" [expr])
narrowing  := "if" expr "is" (Type | Enum.Variant "(" IDENT ")") "{" stmt* "}"
string     := "`" (char | "{" expr "}" | "\\{" | "\\`")* "`"
```
## Five Rules Every Reader and AI Agent Should Know
1. End every statement with a newline (never use semicolons).
2. Write all text literals in backticks (`` `hello {name}` ``); quotes fail with `E001`.
3. Use `div(a, b)` for integer division because `/` returns a `float` or `decimal`.
4. Validate untrusted `Data` with `val as Schema` and handle errors with `or`.
5. Narrow enum payloads with `if x is Enum.Variant(v)` (bind a name, not a literal).

```prpl
test `Language Levels (0-3) and Core Grammar` {
    let level1_val = div(20, 4)
    let level2_ok = level1_val == 5
    let msg = `PRPL levels 0..3 keep grammar uniform`
    assert(level2_ok && msg.contains(`0..3`), `core grammar works identically across levels`)
    print(`level_check={level1_val} grammar=canonical`)
}
```

Output:

```text
level_check=5 grammar=canonical
```

Verified test: `Language Levels (0-3) and Core Grammar` (`2f822e91de9c`).
