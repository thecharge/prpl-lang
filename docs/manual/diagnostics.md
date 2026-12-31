# PRPL Diagnostic Encyclopedia

This encyclopedia catalogs every compile error, warning, and runtime fault from `crates/prpl-diag`.
Query any code interactively with `prpl diag <code>` or dump JSON with `prpl diag --json`.

## Severity Summary

| Prefix | Kind | Exit Code | Behavior |
| :--- | :--- | :---: | :--- |
| `E0xx` | Compile error | `3` | Stops compilation before code generation. |
| `W0xx` | Warning | `0` (`3` under strict mode) | Reports hazards or non-optimal patterns. |
| `F0xx` | Runtime fault | `2` | Traps cleanly with deterministic fault code. |

## Compile-Time Errors (`E001`–`E054`)

| Code | Rule | Cause | Minimal Repro | Exact Fix |
| :--- | :--- | :--- | :--- | :--- |
| `E001` | `S-LEX-3` | Syntax error or reserved word used as a name. | `let if = 1` or `print("hi")` | Use backticks for text and non-reserved identifiers. |
| `E002` | `S-PKG-3` | Unknown name or private name of another package. | `print(unknown_var)` | Define the symbol, import its package, or mark it `export`. |
| `E003` | `S-VAL-3` | A value without `mut` cannot change. | `let x = 1; x = 2` | Declare the binding with `let mut x = 1`. |
| `E004` | `S-CON-4` | A `cap` loop cannot change an outside value. | `for i in [1, 2] cap 2 { sum += i }` | Return values from the loop or use `Board<T>`. |
| `E005` | `S-TYP-12` | Wrong type, variance mismatch, or unchecked optional. | `let n: int = \`hi\`` | Match the declared type or narrow optional values first. |
| `E006` | `S-ERR-5` | Fallible result used without `or` or `is`. | `let raw = read(\`a.txt\`)` | Handle the error with `or exit ...` or `if x is ...`. |
| `E007` | `S-SYN-7` | Function path can end without `return`. | `fn f(b: bool): int { if b { return 1 } }` | Return a value on every branch of the function. |
| `E008` | `S-CTL-6` | Not every enum choice is handled. | `if state is Ok(v) { ... }` | Handle every variant of the enum or add `else`. |
| `E009` | `S-TYP-4` | Whole numbers cannot use slash division. | `let q = 7 / 2` | Use `div(7, 2)` for integers or `float(7) / 2.0`. |
| `E010` | `S-TYP-3` | Whole numbers and floats cannot mix. | `let x = 1 + 2.5` | Convert explicitly with `float(1) + 2.5`. |
| `E012` | `S-TYP-29` | Physical units do not match. | `let d = 5<m> + 2<s>` | Combine only values with matching SI units. |
| `E013` | `S-PKG-10` | Packages form a circular import cycle. | `a` imports `b` and `b` imports `a` | Extract shared types into a third leaf package. |
| `E014` | `S-PKG-7` | Two imported packages share one name. | Two imports bound to the same alias | Add an explicit `as alias` clause to one `use`. |
| `E015` | `S-PKG-27` | Package uses a capability it did not declare. | Calling `http.fetch` without `net` | Declare the required capability in `pkg.toml` `[capabilities]`. |
| `E016` | `S-SEC-3` | Tainted data reaches a sensitive sink. | Passing untrusted input to `os.run` or SQL | Validate or sanitize input with typed schemas before the sink. |
| `E017` | `S-CMP-2` | Code quality gate limit is exceeded. | Function exceeds complexity or line limit | Split the function into smaller helpers within budget. |
| `E018` | `S-CMP-4` | Mutation needs an `allow_mutation` decorator with reason. | Unannotated mutation in strict profile | Refactor to immutable values or add `@allow_mutation(\`reason\`)`. |
| `E019` | `S-CMP-5` | Package exceeds its escape-hatch budget. | Too many `@allow_unsafe` or `@allow_mutation` uses | Remove escape hatches until within package budget. |
| `E021` | `S-DEC-7` | Retrying decorator requires `idempotent` on target function. | `@retry(3)` without `@idempotent` | Make the function idempotent and add `@idempotent`. |
| `E022` | `S-L3-5` | GPU kernel allocates, waits, recurses, or does IO. | Calling `print` inside `@gpu fn` | Keep `@gpu` kernels pure with flat arithmetic only. |
| `E030` | `S-LVL-3` | Feature needs a higher PRPL level. | Using Level 3 construct under `--level 1` | Raise `level` in `pkg.toml` or pass `--level N`. |
| `E031` | `S-CTL-9` | `skip` or `stop` used outside a loop. | Top-level `stop` statement | Move `skip` or `stop` inside a `for` loop body. |
| `E032` | `S-CON-8` | `yield` used outside a generator or loop value. | `yield 1` in non-generator function | Declare return type as `: yield T` on the function. |
| `E033` | `S-PKG-17` | Lockfile hash mismatch or stale frozen lock. | Tampered cache or outdated `prpl.lock` | Run `prpl lock` to refresh digests or restore trusted artifact. |
| `E034` | `S-PKG-4` | Top-level statement appears outside the entry file. | Bare `print(1)` in a library module | Move executable statements into `main.prpl` or a function. |
| `E035` | `S-SEC-5` | Likely secret found in source code. | Hardcoded API key or private PEM token | Load secrets from environment variables or a secret store. |
| `E036` | `S-SEC-5` | Weak cryptographic algorithm is banned. | Using MD5, SHA-1, or disallowed cipher | Switch to SHA-256, BLAKE3, AES-256-GCM, or `std/pqc`. |
| `E037` | `S-KB-5` | Book section title or `kb.toml` is missing. | Missing heading in doc test section | Add a Markdown `# Title` and valid `kb.toml` entry. |
| `E038` | `S-KB-1` | Invalid or duplicate doc page path. | Two `@doc` tests target the same path | Assign each `@doc` test a unique valid output path. |
| `E039` | `S-KB-2` | Doc page lacks title or exceeds 20 words. | Sentence with 25 words in `@doc` prose | Add a title and shorten sentences to 20 words or fewer. |
| `E040` | `S-TST-5` | Statement coverage is below `min_coverage`. | Test suite covers fewer lines than configured | Add tests covering the missing branches and statements. |
| `E041` | `S-TST-6` | Mutation score is below minimum threshold. | Surviving mutants in `prpl mutate` | Add assertions that catch each surviving mutant. |
| `E042` | `S-TST-7` | Two table test cases share one name. | Duplicate `name` rows in `test ... for` | Give every table test row a unique name. |
| `E043` | `S-TST-11` | Test calls an API forbidden for its tier. | `@unit` test performs network or filesystem IO | Move the test to `@integration` or `@e2e`, or mock IO. |
| `E044` | `S-TST-13` | Mutation exclusion needs a plain-English reason. | Bare `@no_mutate` without explanation | Provide a clear reason string in `@no_mutate(\`reason\`)`. |
| `E045` | `S-SET-1` | Invalid section, key, or value in `cluster.toml`. | Unknown key in `cluster.toml` | Fix the section or key to match the cluster schema. |
| `E046` | `S-MEM-20` | Growable work runs outside `mem.limit` in zero-storage mode. | Unbounded list allocation under Level 3 | Wrap growable allocations in `mem.limit(N<KB>) { ... }`. |
| `E047` | `S-MEM-14` | `Board` or `Ring` lacks an explicit value type. | Untyped `board.new()` or `queue.ring(8)` | Annotate the binding with `Board<T>` or `Ring<T>`. |
| `E048` | `S-MEM-22` | `Ring` element type does not have fixed size. | `Ring<text[]>` with variable-size elements | Store fixed-size scalars or bounded records in `Ring<T>`. |
| `E049` | `S-MEM-11` | Package memory backend or zero-storage contract conflict. | Incompatible `[memory]` settings across deps | Align `[memory] supported` backends across the package graph. |
| `E050` | `S-PKG-20` | Invalid package metadata, branch policy, or dirty tree. | `taint = "off"` at Level 3 or raw token in `pkg.toml` | Fix `pkg.toml` policy fields and keep secrets out of manifests. |
| `E051` | `S-PKG-20` | Version bump is lower than compiler-proven breaking diff. | Patch bump after removing an exported function | Bump the major version or run `prpl version --auto`. |
| `E052` | `S-PKG-26` | Dependency license violates package license allowance. | GPL dependency inside an MIT-only package | Replace the dependency or add an audited license exception. |
| `E053` | `S-PKG-15` | Invalid package freeze reason or MVS version conflict. | `[[freeze]]` blocks upgrade or lacks reason | Provide a valid freeze reason or resolve the version pin. |
| `E054` | `S-FN-5` | Duplicate or ambiguous function overload definition. | Two functions with identical name and arity | Rename one function or disambiguate parameter types. |

## Warnings (`W001`–`W010`)

| Code | Rule | Cause | Minimal Repro | Exact Fix |
| :--- | :--- | :--- | :--- | :--- |
| `W001` | `S-ERR-6` | Default `or` expression hides a typed error. | `let x = read(\`a.txt\`) or \`\`` | Inspect the error variant or log before falling back. |
| `W002` | `S-SET-4` | Program overrides a library memory backend hint. | App selects `slab` while library prefers `tree` | Confirm compatibility and run tests under both backends. |
| `W003` | `S-MEM-23` | Loop replaces an outer mutable list or record. | `for i in xs { out = [...out, i] }` | Use `std/buf` or a comprehension instead of repeated copies. |
| `W004` | `S-PKG-15` | Newer security fix exists above frozen package version. | Pinned `[[freeze]]` below patched release | Review the advisory and update the freeze version. |
| `W005` | `S-CON-3` | `cap` loop runs in order because parallel safety could not be proven. | `for x in xs cap 4 { impure(x) }` | Keep loop bodies pure so the compiler can parallelize safely. |
| `W010` | `S-SPELL-1` | Possible spelling error or forbidden term in source or docs. | Typo detected by `prpl spell` | Correct the spelling or add valid domain terms to dictionary. |

## Runtime Faults (`F001`–`F011`)

| Code | Rule | Cause | Minimal Repro | Exact Fix |
| :--- | :--- | :--- | :--- | :--- |
| `F001` | `S-ERR-7` | Assertion condition evaluated to false. | `assert(1 == 2, \`mismatch\`)` | Fix the invariant violation or update the expected test condition. |
| `F002` | `S-ERR-7` | Signed or unsigned whole-number arithmetic overflowed. | `9223372036854775807 + 1` | Check bounds before arithmetic or use `std/bits` wrapping ops. |
| `F003` | `S-ERR-7` | Index fell outside valid list or array bounds. | `let a = [1]; print(a[5])` | Guard indexing with `i < a.len` or use safe accessors. |
| `F004` | `S-ERR-7` | Division or remainder by zero. | `div(10, 0)` or `10 % 0` | Check that the divisor is non-zero before dividing. |
| `F005` | `S-ERR-7` | Type limit check failed without `as`. | Assigning `200` to `int(0, 100)` directly | Validate input with `as MyType or ...` before assignment. |
| `F006` | `S-ERR-7` | Execution exceeded the mutation step limit. | Infinite loop under `prpl mutate` | Ensure loops stop within bounded iteration counts. |
| `F007` | `S-ERR-7` | Test broke its tier boundary at run time. | Dynamic IO inside a `@unit` test | Keep `@unit` tests pure and move IO tests to `@integration`. |
| `F008` | `S-ERR-7` | Memory ran out outside every memory boundary. | Unbounded growth without `mem.limit` | Wrap allocations in `mem.limit(...) { ... } or fallback`. |
| `F009` | `S-ERR-7` | Runtime array shapes did not match. | Adding `array` tensors of shapes `[2, 3]` and `[4]` | Verify matching shapes before element-wise array operations. |
| `F010` | `S-ERR-7` | Invalid regular expression or pattern limit exceeded. | `regex.compile(\`[\`)` | Validate regex syntax and keep patterns within complexity limits. |
| `F011` | `S-ERR-7` | Platform sandbox or Landlock enforcement failed. | Restricted host kernel blocks Landlock syscall | Run on a Landlock-capable kernel or inspect reported `errno`. |

## Executable Verification Example

```prpl
// Trigger E001: use double quotes instead of backticks -> replace with `hello`.
// Trigger E009: 7 / 2 -> replace with div(7, 2).
// Trigger F004: div(10, 0) -> guard divisor != 0.
fn safe_div(a: int, b: int): int {
    if b == 0 {
        return 0
    }
    return div(a, b)
}
```
