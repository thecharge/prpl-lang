# PRPL Language Specification, Draft 6 (Normative)

> Intuition follows form. Form follows function.

## 0. About this specification

**S-DOC-1** (R-DOC-2) This document is normative. A conforming implementation MUST follow every rule marked with an ID.

**S-DOC-2** (R-DOC-2) "MUST" means required. "SHOULD" means strongly recommended. "MAY" means allowed.

**S-DOC-3** (R-DOC-1) Every sentence in this spec, in error messages, and in `llms.txt` MUST have 20 words or fewer.

**S-DOC-4** (R-DOC-2) Each rule names the requirements it serves, such as (R-SYN-4). `REQUIREMENTS.md` lists them.

**S-DOC-5** (R-TOOL-6) The reference implementation is the PRPL VM in `vm/`. The conformance suite is in `conformance/`. The proofs are in `proofs/`.

**S-DOC-6** (R-GEN-4, R-GEN-5) Each concept MUST have one form. A new concept MUST use a plain word, such as `or`, `cap`, `skip`, or `stop`.

### 0.1 The three people

**S-PER-1** (R-PER-1) The first 15 minutes teach 8 ideas: `print`, `let`, `let mut`, text with values, lists, `if`, `for`, and `fn`. The first 2 hours add 12 more. `prpl learn` MUST follow this order.

**S-PER-2** (R-PER-2) The small-model kit is `llms.txt`, `prpl.gbnf`, and `prpl check --json`. Each release MUST report how many of 50 tasks a 1B model solves with this kit.

**S-PER-3** (R-PER-3) A program MUST print the same numbers with any `cap` value, any number of workers, and either memory backend.

### 0.2 Levels

**S-LVL-1** (R-GEN-6) A program has a level: 1 (Script), 2 (App), or 3 (System).

**S-LVL-2** (R-GEN-6) A script without `pkg.toml` MUST run at Level 1. `pkg.toml` sets the level of a package.

**S-LVL-3** (R-GEN-6) Using a feature above the program level MUST give error E030. The message MUST name the needed level.

**S-LVL-4** (R-GEN-6, R-PER-1) Error messages at a level MUST NOT use words from a higher level.

| Level | Features added |
|---|---|
| 1 | `let`, `let mut`, `if`, `for`, `fn`, records, lists, limits, `as`, `or`, destructuring, spread, pipelines, `test` |
| 2 | Enums, `is`, `T or E`, generics, `cap`, generators, packages, decorators, units, arrays, `prove` |
| 3 | Sized numbers, `@pack`, `@align`, `@pin`, `extern`, `@gpu`, `@stage`, memory settings |

---

## 1. Lexical structure

**S-LEX-1** (R-SYN-1) Source files MUST be UTF-8. A file name MUST end in `.prpl`.

**S-LEX-2** (R-SYN-2) A comment starts with `//` and runs to the end of the line.

**S-LEX-3** (R-GEN-1) These 27 words are reserved. A reserved word used as a name MUST give error E001.

`as` `cap` `defer` `else` `enum` `exit` `export` `extern` `false` `fn` `for` `if` `in` `is` `let` `mut` `null` `or` `prove` `return` `skip` `stop` `test` `true` `type` `use` `yield`

**S-LEX-4** (R-GEN-1) These words are special in one place only, and MAY be names: `auto`, `check`, `_`.

**S-LEX-5** (R-SYN-3) A name matches `[a-zA-Z_][a-zA-Z0-9_]*`. A record field MAY use a reserved word as its name.

**S-LEX-6** (R-TYP-1) Number literals:

| Form | Example | Type |
|---|---|---|
| Decimal | `42`, `1_000` | `int` |
| Hex | `0xFF` | `int` |
| Binary | `0b1010` | `int` |
| Fraction | `3.14`, `6.02e23` | `float` |
| With a unit | `9.81<m/s^2>` | `float` with that unit |

**S-LEX-7** (R-SYN-10) Backticks delimit text on one or more lines. `{expr}` inside text inserts a value. `\{` is a literal brace.

**S-LEX-8** (R-SYN-3) The lexer MUST take the longest match.

---

## 2. Syntax

**S-SYN-1** (R-SYN-3) The file `prpl.gbnf` is the normative grammar of canonical PRPL.

**S-SYN-2** (R-SYN-2) `prpl fmt` MUST print canonical form. `prpl fmt --check` MUST fail when a file is not canonical.

**S-SYN-3** (R-SYN-2) The compiler SHOULD accept other spacing. It MUST then suggest `prpl fmt`.

**S-SYN-4** (R-SYN-1) One statement goes on one line. Semicolons MUST give error E001.

**S-SYN-5** (R-SYN-1) A statement continues on the next line only in these cases:

1. The line ends inside `( )`, `[ ]`, or `{ }`.
2. The line ends with a binary operator.
3. The next line starts with `|>`.

**S-SYN-6** (R-SYN-2) `else` MUST be on the same line as the closing brace before it.

**S-SYN-7** (R-SYN-9) A function with a return type MUST end every path with `return`, `exit`, or a fault. Otherwise error E007.

### 2.1 Operators

**S-SYN-8** (R-SYN-3) Operators bind in this order, tightest first:

| Row | Operators | Meaning |
|---|---|---|
| 1 | `x.f`, `f(x)`, `x[i]` | Field, call, index |
| 2 | `^` | Power, from right to left |
| 3 | `-x`, `!x` | Negative, not |
| 4 | `*`, `/`, `%` | Multiply, divide, remainder |
| 5 | `+`, `-` | Add, subtract |
| 6 | `as` | Check and convert |
| 7 | `..` | Range, end left out |
| 8 | `<`, `<=`, `>`, `>=`, `is` | Compare, check a choice |
| 9 | `==`, `!=` | Equal, not equal |
| 10 | `&&` | And |
| 11 | `\|\|` | Or, for `bool` values |
| 12 | `\|>` | Pipeline |
| 13 | `or` | Handle an error or `null` |
| 14 | `=>` | Short function |

**S-SYN-9** (R-SYN-3) Comparisons MUST NOT chain. `a < b < c` MUST give error E001.

**S-SYN-10** (R-GEN-5) Operands MUST be evaluated from left to right. `&&` and `||` MUST skip the right side when the left side decides the result.

---

## 3. Types

### 3.1 Basic types

**S-TYP-1** (R-TYP-1) The basic types are `int`, `float`, `text`, `bytes`, `bool`, and `void`.

**S-TYP-2** (R-TYP-1) `int` is a signed 64-bit whole number. `float` is an IEEE 754 64-bit number.

**S-TYP-3** (R-GEN-3) PRPL MUST NOT convert numbers implicitly. Mixing `int` and `float` in one operation MUST give error E010. The exponent of `^` MAY be an `int`.

**S-TYP-4** (R-GEN-3) Dividing two scalar integers with `/` MUST give error E009.
`div(a, b)` divides whole numbers and rounds toward zero.
With a list or array operand, `/` on integer elements applies the same checked division as `div`.

**S-TYP-5** (R-GEN-3) `float(n)` converts an `int` to a `float`. `round`, `floor`, and `int` convert a `float` to an `int`.

### 3.2 Compound types

**S-TYP-6** (R-TYP-2) A record type lists named fields: `{ name: text, age: int }`. Records are structural. Two record types with the same fields and field types are the same type.

**S-TYP-7** (R-TYP-2, R-MEM-8) A record without `@pack` or `@align` MUST compile to a C struct with natural alignment. A record with `@pack` or `@align` is a distinct type. It MUST NOT convert silently to another type.

**S-TYP-8** (R-TYP-3) `T[]` is a list. `T[N]` is a fixed array of exactly N items.

- A list MUST have one element type. Every item MUST fit it.
- Mixing unrelated types requires an explicit `any` element type, such as `let xs: any[] = [1, true]`.
- A declared parameter such as `params: list<any>` also supplies this type. Inference MUST NOT silently choose `any`.

**S-TYP-9** (R-TYP-3) `A | B` is a union. `A & B` is an intersection. It has all fields of both records.

**S-TYP-10** (R-TYP-3) `enum Name { A(T1, T2), B }` declares choices. Code MUST name a choice with its enum: `Name.A(x, y)`.

**S-TYP-11** (R-TYP-4) `T?` holds a value of type `T` or `null`. A field `name?: T` and a parameter `name?: T` can be missing. Then they are `null`.

**S-TYP-12** (R-TYP-4) Using a `T?` value as a `T` without a check MUST give error E005. A check is `if x != null`, `x or default`, or `if x is T`.

- Comparisons with `null`, including `null == x`, can guard an optional.
- Other comparisons, including `==` and `!=`, require a prior null check for each optional operand.
- `x != null && x == 1` checks `x` before comparing it with `1`.
- The check holds only on paths where the value cannot be null. A possible write cancels it.

**S-TYP-13** (R-TYP-8) A field with `= value` has a default. Validation and record literals with a declared type MUST fill in the default.

### 3.3 Generic types and value parameters

**S-TYP-14** (R-TYP-5) A type MAY take type parameters and value parameters: `type Page<T, size: int> = { items: T[](0, size) }`.

**S-TYP-15** (R-TYP-5) A value parameter MUST have type `int`, `float`, `text`, or `bool`. Its argument MUST be a literal or another value parameter.

**S-TYP-16** (R-TYP-5, R-FN-4) The compiler MUST make one specialized copy per distinct set of arguments. `Money<"EUR">` and `Money<"USD">` are different types.

### 3.4 Limits and checks

**S-TYP-17** (R-TYP-6) `int(lo, hi)` and `float(lo, hi)` allow values from `lo` to `hi`, both included. `_` means no limit.

**S-TYP-18** (R-TYP-6) `text(lo, hi)` and `T[](lo, hi)` limit the length.

**S-TYP-19** (R-TYP-6) A third argument gives the error message: `text(1, 50, "Name must have 1 to 50 letters")`.

**S-TYP-20** (R-TYP-7) `T check(x => condition, "message")` adds a rule. The condition MUST NOT allocate, wait, or change data.

**S-TYP-21** (R-TYP-6) A value with narrower limits MAY flow into a type with wider limits. The other way MUST use `as` or a proof.

### 3.5 Validation with `as`

**S-TYP-22** (R-TYP-8) `x as T` checks `x` against `T`. Its type is `T or ValidationError`.

**S-TYP-23** (R-TYP-8) If `x` is already an error, `x as T` MUST give that error unchanged.

**S-TYP-24** (R-TYP-8) `as` MUST check every field, limit, and `check` rule. On failure, the `ValidationError` MUST name the field path and the message.

**S-TYP-25** (R-TYP-8) `read(path)` gives data that remembers its format. `as` MUST parse JSON, CSV, and plain lines. Parquet is optional at Level 1.

- A JSON string can contain the escape `\u0000`. Parsing MUST preserve the zero character and all following characters.
- Text operations MUST count the zero character. JSON output MUST escape it. A raw control character makes JSON invalid.
- When validating JSON as `int`, the input MUST be a JSON integer. The JSON string `"1"` fails validation.
- This rule applies inside records and lists, including request bodies. Explicit conversion from plain text with `as int` remains valid.

**S-TYP-26** (R-TYP-8, R-GEN-2) The validator MUST read its input once. It MUST NOT allocate except for the result value.

**S-TYP-27** (R-SEC-1) `as` MUST NOT remove taint.

### 3.6 Units

**S-TYP-28** (R-TYP-9) `float<unit>` is a float with a physical unit. A unit is a product of base names with whole-number powers, such as `m/s^2`.

**S-TYP-29** (R-TYP-9) `+`, `-`, and comparisons MUST have equal units on both sides. Otherwise error E012.

**S-TYP-30** (R-TYP-9) `*` adds unit powers. `/` subtracts them. `^ n` multiplies them by `n`.

**S-TYP-31** (R-TYP-9) Units MUST cost nothing at run time in compiled code.

### 3.7 Arrays

**S-TYP-32** (R-TYP-10) `T[N, M]` is an array with a fixed shape. `_` is a size known only at run time.

**S-TYP-33** (R-TYP-3, R-TYP-10) Arithmetic on lists and fixed arrays MUST apply the scalar operator to corresponding elements.

- Broadcasting MUST follow NumPy rules. Each pair of trailing axes must match or include a size of one.
- Scalar type rules, bounds and overflow checks apply to every element.
- `[1, 2] + [3, 4]` gives `[4, 6]`. `[2, 3] * [4, 5]` gives `[8, 15]`.
- Join with spread. `[...[1, 2], ...[3, 4]]` gives `[1, 2, 3, 4]`.

**S-TYP-34** (R-TYP-10) `a[i, j]` reads one element. `a[lo:hi, :]` slices. `:` alone means the whole axis.

**S-TYP-35** (R-TYP-10) The checker knows the size of an axis from `T[N, M]` or from a list literal.

- When known sizes conflict in math, in `matmul`, or in a `let` with a type, the result is E005.
- A position outside a known axis is also E005.
- Each engine MUST check sizes known only at run time. A conflict there is fault F009.
- A `let mut` list can change its length, so the checker does not keep its size.

### 3.8 Static checking

The checker finds type errors before any code runs. A function that never runs is checked too.

```mermaid
graph LR
    S["source"] --> P["parse"] --> N["names, levels, gates"] --> T["types"] --> R{"errors?"}
    R -->|"yes"| E["exit code 3, nothing runs"]
    R -->|"no"| X["run"]
```

**S-CHK-1** (R-CHK-1) Every expression MUST get a type before the program runs. The checker MUST report E005, E006, E009, E010, and E012 without running code.

**S-CHK-2** (R-CHK-1) Some values have no type that the checker can know, like data from `read`. Their type is `any`. A value of type `any` MUST NOT cause a type error. `as` turns it into a checked type.

**S-CHK-3** (R-CHK-1) A value MUST fit the place it goes. Places are a typed `let`, a function input, a field, a list item, a `return`, and a `yield`.

- `int` and `float` never fit each other. Neither do text, bool, and numbers.
- A `float` with a unit fits only the same unit. A plain `float` and a unit do not fit each other.
- `null` fits only an optional type `T?`. An optional value fits `T` only after a check.
- A result `T or E` fits `T` only after `or` or `is`. Otherwise the error is E006.
- A record fits a record type when it has every field that the type needs, with fitting types.
- A declared type with arguments, like `Money<"EUR">`, fits only the same arguments.

**S-CHK-4** (R-CHK-1) An `is` check narrows a name. When the checked branch always leaves, the code after it sees the other case:

- after `if x is null { return }`, `x` is not optional,
- after `if r is SomeError { return }`, `r` is the success type,
- after one branch per choice of the error enum, each leaving, `r` is the success type.

**S-CHK-5** (R-CHK-1, R-TYP-5) A call binds type parameters and value parameters from its inputs. The checker MUST check a generic body again for each set of bound types, like a template.

**S-CHK-6** (R-CHK-1) A call with several versions of a function picks the first version that fits. When none fits, the error is E005.

**S-CHK-7** (R-CHK-1) Built-in functions and standard packages have types. A name that a standard package does not have is E002.

**S-CHK-8** (R-CHK-1) `any()` MUST appear only in `test` and `prove` blocks, where the type it must make is known.

---

## 4. Values and mutation

**S-VAL-1** (R-SYN-4) `let name = expr` declares a value. It MUST NOT change.

- A second binding of a name in the same block MUST give E014 at the second declaration.
- This includes `let mut` and destructuring. The discard pattern `_` binds no name.
- A nested block MAY declare the same name. The outer binding is visible again after the block.

**S-VAL-2** (R-SYN-5) `let mut name = expr` declares a value that can change.

**S-VAL-3** (R-SYN-4) Assigning to a value without `mut` MUST give error E003. The fix MUST be "add mut".

**S-VAL-4** (R-FN-2) Arguments pass by fixed reference. A value of 16 bytes or less SHOULD pass in registers.

**S-VAL-5** (R-SYN-5) A parameter `mut x: T` lets the function change the caller's value.

- The argument MUST name a mutable binding. A `let mut` binding or another `mut` parameter qualifies.
- For `fn inc(mut x: int)`, both `inc(r)` and `inc(mut r)` change the same caller binding.
- Both forms MUST reject fixed bindings and temporary values. The marker cannot make a binding mutable.
- The caller MUST use the marker only for a mutable parameter.
- Two mutable parameters in one call MUST use different bindings. Repeating a binding reports E003 on the second argument. A read-only argument still receives a copy of the value.
- A generator MUST reject a `mut` parameter at its declaration with E003. Use a value parameter for a snapshot or a shared handle for shared state.

```prpl
fn inc(mut x: int) {
    x += 1
}
let mut r = 3
inc(r)
inc(mut r)
print(r)
```

**S-VAL-6** (R-SYN-5, R-TOOL-2) Every `mut` declaration and every assignment MUST appear in `prpl ast` as a mutation.

**S-VAL-7** (R-SYN-11) Destructuring forms:

| Form | Meaning |
|---|---|
| `let { a, b } = r` | Take fields `a` and `b` |
| `let { a: x } = r` | Take field `a` into `x` |
| `let { a = 1 } = r` | Use `1` when `a` is `null` |
| `let { a, ...rest } = r` | Put the other fields in `rest` |
| `let [x, y] = xs` | Take the first two items |
| `let [x, ...rest] = xs` | Take the first item, then the rest |
| `let [_, y] = xs` | Skip the first item |

**S-VAL-8** (R-SYN-11) A list item from destructuring without a default has type `T?`. Items of a fixed array are never optional.

**S-VAL-9** (R-SYN-11) Spread forms: `{ ...r, a: 1 }`, `[...xs, 4]`, and `f(...xs)`. Fields on the right win.

**S-VAL-10** (R-SYN-11) Spread in a call MUST fill only a rest parameter `...name: T[]`. A rest parameter MUST be last.

**S-VAL-11** (R-MEM-8) Spreading a record into a typed record copies each field. `prpl ast` MUST show the copy.

---

## 5. Control flow

### 5.1 `if` and `is`

**S-CTL-1** (R-SYN-6) `if cond { } else { }` chooses. `cond` MUST be a `bool`.

**S-CTL-2** (R-SYN-6) `x is Enum.Choice(a, b)` is true when `x` holds that choice. Inside the `if` block, `a` and `b` hold its data.

**S-CTL-3** (R-SYN-6) `x is T` is true when a union value holds type `T`. Inside the block, `x` has type `T`.

**S-CTL-4** (R-SYN-6) `x is null` is true when an optional is empty.

**S-CTL-5** (R-SYN-6, R-ERR-3) After `if x is C { ... }` where the block always leaves, `x` MUST NOT hold `C` in the code that follows.

**S-CTL-6** (R-SYN-6, R-ERR-3) A function MAY end without `return` when `if ... is` blocks return for every enum choice. A missing choice MUST give error E008 that names it.

### 5.2 `for`

**S-CTL-7** (R-SYN-7) `for` has four forms:

| Form | Meaning |
|---|---|
| `for x in items { }` | Once for each item |
| `for x in items cap N { }` | Each item, up to N at the same time |
| `for cond { }` | Again while `cond` is true |
| `for { }` | Forever |

**S-CTL-8** (R-SYN-7) `a..b` counts from `a` up to `b - 1`. `a` and `b` MUST be `int`.

**S-CTL-9** (R-SYN-8) `skip` goes to the next round. `stop` leaves the nearest loop. Outside a loop, both MUST give error E031.

**S-CTL-10** (R-SYN-8) `exit "message"` prints the message to standard error and ends the program with code 1. `exit` alone ends it with code 0.

### 5.3 `defer` and `assert`

**S-CTL-11** (R-ERR-4) `defer expr` runs `expr` when the block ends. It runs on every exit: normal end, `return`, `skip`, `stop`, errors, and faults.

**S-CTL-12** (R-ERR-4) Many `defer` lines run in reverse order.

**S-CTL-13** (R-ERR-5) `assert(cond, "message")` faults with F001 when `cond` is false. After `assert(cond)`, the compiler MAY treat `cond` as true.

---

## 6. Functions and decorators

**S-FN-1** (R-FN-1) `fn name(a: T, b?: U, c: V = d): R { }` declares a function. No return type means `void`.

**S-FN-2** (R-FN-3) `x => expr` and `(x: T) => expr` are short functions. A block body MUST use `return`.

**S-FN-3** (R-FN-3) A short function copies the values it uses. It MUST NOT change captured values. Doing so MUST give error E003.

**S-FN-4** (R-FN-4) `fn name<T, n: int>(...)` is generic. The compiler MUST check each specialized copy. A missing function for `T` MUST give error E002 at the call.

**S-FN-5** (R-FN-1) Functions MAY share a name when their first parameters have different types. The call picks the function by the first argument type.

**S-FN-6** (R-FN-1) `fn(T): R` is a function type. `fn(T): R or E` is a function type that can fail.

### 6.1 Decorators

**S-DEC-1** (R-DEC-1) A decorator is a line `@name` or `@name(args)` before a declaration.

**S-DEC-2** (R-DEC-1) The built-in decorators are:

| Decorator | Level | Meaning |
|---|---|---|
| `@allow_mutation("reason")` | 3 | Allows `mut` when the mutation gate is `"error"` |
| `@allow_unsafe("reason")` | 3 | Allows `extern` calls and raw memory |
| `@ignore_metric("rule", "reason")` | 2 | Skips one gate for one declaration |
| `@pack` | 3 | No padding. Field order kept. |
| `@align(n)` | 3 | Alignment of `n` bytes |
| `@pin` | 3 | Memory never moves or spills |
| `@memory("tree")` | 3 | Backend hint for one function |
| `@no_suspend` | 3 | The function never waits |
| `@checkpoint("1h")` | 3 | Save the task on a schedule |
| `@isolate` | 2 | Faults become `Fault` errors at this function |
| `@gpu` | 3 | Compile as a GPU kernel |
| `@stage("name")` | 3 | Place on a cluster stage |
| `@idempotent` | 2 | Safe to run twice |
| `@decorator` | 2 | Declares a user decorator |
| `@doc("path")` | 1 | Makes a test a page of the book, as in section 14.1 |
| `@integration` | 1 | Marks an integration test, as in S-TST-11 |
| `@e2e` | 1 | Marks an end-to-end test, as in S-TST-11 |
| `@mutate_skip("reason")` | 1 | Mutation tests skip this function, as in S-TST-13 |

**S-DEC-3** (R-DEC-1, R-CMP-3) Every reason string MUST appear in `prpl ast` and in the `prpl sec` report.

**S-DEC-4** (R-DEC-2) `@decorator fn d(args..., f: fn(...): R): fn(...): R` declares a user decorator. Its last parameter is the decorated function.

**S-DEC-5** (R-DEC-2) The compiler MUST run a user decorator at compile time. The result replaces the decorated function. No closure object MAY remain at run time.

**S-DEC-6** (R-DEC-2) Decorators apply from the bottom up. The decorator nearest the declaration applies first.

**S-DEC-7** (R-DEC-1) `@retry` and other user decorators that call the function again MUST require `@idempotent`. Otherwise error E021.

```prpl
@decorator
fn retry<T, E>(times: int(1, 10), f: fn(): T or E): fn(): T or E {
    return () => {
        let mut result = f()
        for attempt in 1..times {
            if is_ok(result) {
                return result
            }
            result = f()
        }
        return result
    }
}

@retry(3)
@idempotent
fn fetch_price(id: int): float or HttpError {
    let res = http.get(`https://shop.example/price/{id}`) or return
    return res.body as float or return HttpError.BadBody
}
```

---

## 7. Errors and faults

**S-ERR-1** (R-ERR-1) `fn f(): T or E` returns a `T` or an `E`. `E` MUST be an enum or a union of enums. `T` and `E` MUST NOT overlap.

**S-ERR-2** (R-ERR-1) `return v` returns an error when `v` has the error type. Otherwise it returns a success.

**S-ERR-3** (R-ERR-2) The `or` forms:

| Form | On `null` or an error |
|---|---|
| `x or d` | The value is `d` |
| `x or return` | Return the same error from this function |
| `x or return e` | Return `e` from this function |
| `x or exit "msg"` | Exit the program with the message |
| `x or skip` | Go to the next loop round |
| `x or stop` | Leave the loop |

For `x or d`, the fallback `d` MUST fit the success type of `x`.
For an optional `T?`, that type is `T`. A type mismatch gives E005.
A call returning `void or E` cannot recover with a text value.
Forms that leave the current path, such as `or exit`, do not produce a fallback value.

**S-ERR-4** (R-ERR-2) `or` MUST be on the same line as its left side.

**S-ERR-5** (R-ERR-3) Using a value of type `T or E` as a `T` MUST give error E006. The fix is `or` or `if ... is`.

**S-ERR-6** (R-ERR-3) At Level 2 and above, `x or d` that hides a typed error SHOULD give warning W001.

**S-ERR-7** (R-ERR-5) A fault is a bug, not an expected error. Faults are:

| Code | Fault |
|---|---|
| F001 | `assert` failed |
| F002 | Whole-number overflow |
| F003 | Index outside a list |
| F004 | Division by zero |
| F005 | A limit failed without `as` |
| F006 | A run passed its step limit. Only `prpl mutate` sets a limit. |
| F007 | A test broke its tier, as in S-TST-11, or used `std/testing` outside a test |
| F008 | Memory ran out outside every memory boundary, as in S-MEM-21 |
| F009 | Array sizes known only at run time do not fit, as in S-TYP-35 |
| F010 | A regular expression is invalid or exceeds the pattern limits |

**S-ERR-8** (R-ERR-5) A fault MUST stop the current task. It MUST run that task's `defer` lines and free its region. The parent then gets the fault.

**S-ERR-9** (R-ERR-5) At the top, a fault MUST print its code and message and end the program with code 2.

**S-ERR-10** (R-DEC-1) `@isolate` on a function MUST turn a fault inside it into the error value `Fault`.

---

## 8. Concurrency and streams

**S-CON-1** (R-CON-1) Any function MAY wait. Code MUST NOT mark functions as async.

**S-CON-2** (R-CON-2) `for x in items cap N` runs up to N rounds at the same time. N MUST be a positive `int` literal or `auto`.

**S-CON-3** (R-CON-3) A `cap` loop MUST finish every round before the next statement runs.

**S-CON-4** (R-CON-4) The body of a `cap` loop MUST NOT assign to any value declared outside it. It MUST NOT pass such a value to a `mut` parameter. Either MUST give error E004.

**S-CON-5** (R-CON-4) Because of S-CON-4, every order of rounds MUST give the same results and the same outside values. Proof P2 shows this.

**S-CON-6** (R-CON-3) When a round fails with an error that is not handled, the runtime MUST cancel rounds that did not start. It MUST let started rounds finish their `defer` lines. The loop then gives the error.

**S-CON-7** (R-STR-2) A `for` loop used as a value MUST give a stream of its `yield` values. Values MUST keep the input order, even with `cap`.

**S-CON-8** (R-STR-2) `yield` belongs to the nearest `for` used as a value. Otherwise it belongs to the enclosing generator function. Elsewhere, `yield` MUST give error E032.

**S-CON-9** (R-CON-5) `sum`, `min`, `max`, and `mean` on `float` streams MUST add in blocks of 4,096 items in a fixed binary tree. The result MUST NOT depend on the number of workers. Proof P4 covers this.

### 8.1 Generators and pipelines

**S-STR-1** (R-STR-1) `fn f(): yield T` is a generator. Calling it gives a stream. The body runs only when a consumer pulls a value.

A saved stream can outlive the caller. Generator parameters MUST follow the restriction on `mut` in S-VAL-5.

Each traversal of a saved generator stream MUST start at the beginning with its original arguments. The generator repeats the effects of the rounds that the consumer pulls. Exhaustion, `stop` or `take` ends only that traversal. An empty `take(0)` does not enter the generator. Derived pipelines MUST leave the saved stream unchanged.

**S-STR-2** (R-STR-3) A stream MUST be pull-based. A stage MUST NOT produce a value before the next stage asks for it.

**S-STR-3** (R-SYN-12) `a |> f(b)` MUST mean `f(a, b)`.

**S-STR-4** (R-STR-3) `map`, `filter`, and `take` on a stream MUST give a stream. They MUST NOT build a list.

**S-STR-5** (R-STR-3) `collect` MUST turn a stream into a list.

```prpl
fn count_up(limit: int): yield int {
    let mut i = 0
    for i < limit {
        yield i
        i += 1
    }
}

let evens = count_up(1_000_000_000)
    |> filter(n => n % 2 == 0)
    |> take(5)
    |> collect()
```

The generator above only runs 9 rounds, because `take(5)` stops pulling after five even numbers.

---

## 9. Packages

### 9.1 Packages and files

**S-PKG-1** (R-PKG-1) A package is a folder. All `.prpl` files in it share one namespace. Order of files MUST NOT matter.

**S-PKG-2** (R-PKG-11) A file that ends in `_test.prpl` is a test file. It belongs to the package. Builds MUST leave it out. `prpl test` MUST include it.

**S-PKG-3** (R-PKG-3) Names are private to the package. `export` makes a name visible to other packages. Using a private name of another package MUST give error E002.

**S-PKG-4** (R-PKG-1) Top-level statements MUST appear only in the entry file. The entry file is set by `entry` in `pkg.toml`, or is the file given to `prpl run`.

### 9.2 Names and imports

**S-PKG-5** (R-PKG-2, R-PKG-5) ``use `p``` imports package `p`. The default name of ``use `p/sub``` is `sub`.
Write ``use `p/sub` as reports`` to select public members with `reports` in this file.
Each local name MUST be unique. Two names for one module share its version, capabilities and initialization.

**S-PKG-6** (R-PKG-5) The first part of a `use` path MUST be one of these:

1. `std`, for the standard library
2. The `name` of this package in `pkg.toml`
3. A key in the `[dependencies]` table of `pkg.toml`

**S-PKG-7** (R-PKG-6) Two imports in one file that give the same name in code MUST give error E014. The message MUST say to rename one dependency key in `pkg.toml`.

**S-PKG-8** (R-PKG-6) A dependency key MUST NOT equal a folder name of this package. Otherwise `prpl` MUST give error E014 in `pkg.toml`.

**S-PKG-9** (R-PKG-5) The key renames a dependency: `geo = { package = "geometry", version = "1.2" }`. Code then writes `use "geo"`.

**S-PKG-10** (R-PKG-4) Circular imports MUST give error E013. The message MUST list the whole cycle.

**S-PKG-11** (R-PKG-2) Wildcard imports MUST NOT exist. Every outside name MUST show its package, as in `http.get`.

### 9.3 Versions and resolution

**S-PKG-12** (R-PKG-7) A package identity is its name plus its major version. `json@1` and `json@2` are different packages.

**S-PKG-13** (R-PKG-7) One build MAY hold two major versions of one package. Each importer sees the major version it declared.

**S-PKG-14** (R-PKG-7) Types from different identities are different. Plain records still match by shape, under S-TYP-6.

**S-PKG-15** (R-PKG-8) Within one identity, `prpl` MUST pick a version with minimal version selection. That is the highest minimum that any importer asks for.

**S-PKG-16** (R-PKG-8) `prpl.lock` MUST record, for each package: identity, exact version, source, and SHA-256 hash of its files.

**S-PKG-17** (R-PKG-8) A build with a lock file MUST use exactly the locked dependency versions.
A dependency hash mismatch MUST give error E033. Workspace sources follow S-PKG-23.

**S-PKG-18** (R-PKG-9) A dependency source is one of: a registry version, a git URL with `tag` or `rev`, or a local `path`.

**S-PKG-19** (R-PKG-9) `[registries]` names private registries. A dependency picks one with `registry = "name"`.

**S-PKG-20** (R-PKG-7) `prpl publish` MUST compare the public signatures with the last version. A breaking change MUST need a new major version.

**S-PKG-21** (R-PKG-7) Every exported symbol MUST be linked under a name made of: package, major version, name, and type hash. Two `extern` symbols with one C name MUST give a link error that names both packages.

### 9.4 Workspaces

**S-PKG-22** (R-PKG-10) A root `pkg.toml` with `[workspace]` lists member folders with `members = ["libs/*", "apps/*"]`.

**S-PKG-23** (R-PKG-10) A workspace MUST have one `prpl.lock` at its root. Members MUST share it.

- Commands run inside a member MUST find the root lock. They MUST NOT create another lock in the member.
- The lock records every member, including the entry package, and every external dependency, including local paths.
- After a recorded source changes, `check`, `test`, `run` and `build` MUST report E033 before using it. Restore the source or run `prpl lock` to refresh the root lock.
- `prpl lock --frozen` MUST verify all recorded hashes, including recorded member hashes.

**S-PKG-24** (R-PKG-10) `[workspace.dependencies]` declares shared versions. A member uses one with `name = { workspace = true }`.

**S-PKG-25** (R-PKG-10) `[workspace.compliance]` sets default gates for members. A member MAY make them stricter, not looser.

### 9.5 Capabilities

**S-PKG-26** (R-PKG-12) `[capabilities]` in `pkg.toml` declares what a package may touch: `net`, `fs`, `exec`, `ffi`, `gpu`.

**S-PKG-27** (R-PKG-12) Using a standard package that needs a capability not declared MUST give error E015.

| Package | Needs |
|---|---|
| `std/http` | `net = true` |
| `std/fs` writes | `fs = "write"` |
| `std/os` | `exec = true` |
| `extern fn` | `ffi = true` |
| `std/gpu` | `gpu = true` |

**S-PKG-28** (R-PKG-12) A dependency MUST NOT use more than its own declared capabilities. An importer MAY lower them: `csv = { version = "1.4", capabilities = { fs = "read" } }`.

**S-PKG-29** (R-PKG-12) A script without `pkg.toml` has every capability. Capabilities apply to packages.

---

## 10. Memory

### 10.0 Settings in `cluster.toml`

```toml
[memory]
backend = "slab"            # auto, tree, or slab
spill = "disk"              # disk or none
budget = "64MB"

[memory.packages]
geometry = "tree"           # this package uses another backend

[scheduler]
mode = "work_stealing"      # or pinned
cores = 4

[telemetry]
mode = "off"                # off, file, or stream
```

**S-SET-1** (R-SET-1) `cluster.toml` next to the program sets how it runs. Every section and key MUST be checked before the program runs. A wrong one is E045.

**S-SET-2** (R-MEM-7, R-SET-1) `[memory] backend` picks the backend for the program. `--memory` on the command line wins over it.

**S-SET-3** (R-MEM-7) `[memory.packages]` MAY give one package another backend. Values still cross packages without conversion, as in S-MEM-12.

**S-SET-4** (R-MEM-7) A library MAY only hint, with `[memory] hint` in its pkg.toml or `@memory` on a function. When the program does not follow a hint, the result is warning W002.

**S-SET-5** (R-DST-1) `[scheduler] mode` is `work_stealing` or `pinned`. With work stealing, the first free worker takes the next round. With pinned, round `i` always runs on worker `i mod n`. `cores` sets the number of workers for `cap auto`. The output MUST be the same in both modes.

**S-SET-6** (R-OBS-2) Telemetry is off by default. `mode = "file"` writes one span per line, in OpenTelemetry JSON, at the end of the run.

**S-SET-7** (R-OBS-2) `mode = "stream"` sends spans while the program runs, without blocking it. A full queue drops spans and counts them.

**S-SET-8** (R-MEM-12) `[memory] budget` sets a memory budget. `prpl profile` MUST say whether the peak stays within it.

**S-MEM-1** (R-MEM-1) Values live in three tiers: the stack, regions, and manual memory.

**S-MEM-2** (R-MEM-1) A value that never leaves its function and has a known size SHOULD live on the stack.

**S-MEM-3** (R-MEM-2) Every task owns a region. Every block inside a task owns a scope in that region.

**S-MEM-4** (R-MEM-2) When a block ends, its scope MUST free all of its memory in one step.

**S-MEM-5** (R-MEM-3) A reference MUST point into its own scope or an older one. It MUST NOT point into a younger scope. Proof P3 shows that this rule prevents use after free.

**S-MEM-6** (R-MEM-4) A returned value MUST go into the caller's scope. Or its pages MUST move to the caller in one step.

**S-MEM-7** (R-MEM-2) A round of a normal loop is a scope, not a task. A round of a `cap` loop runs in a task.

**S-MEM-8** (R-MEM-1) Manual memory comes from `std/pool` or from C. C memory MUST be `@pin` and MUST be freed by C code.

**S-MEM-9** (R-MEM-5) The runtime MUST offer three backends: `tree`, `slab`, and `auto`. All MUST follow S-MEM-3 to S-MEM-6.

**S-MEM-10** (R-MEM-5) Program output MUST NOT depend on the backend. Only time and peak memory MAY differ.

**S-MEM-11** (R-MEM-7) Memory settings belong to the whole program. Only the application's `cluster.toml` MAY set them. A library MAY only hint with `@memory`.

**S-MEM-12** (R-MEM-7) Values MUST cross package boundaries without conversion. All packages share one pointer format and one owner table.

**S-MEM-13** (R-MEM-9) A pointer is a 32-bit slot number in one address space. Each number points to a 16-byte unit. `pointer_bits = 64` raises the limit.

**S-MEM-14** (R-MEM-6) The blackboard is a versioned map. A write makes a new version. A task MUST see one version for its whole life.

- A board keeps values of one type: `let cache: Board<int> = board.open("cache")`.
- `board.put` checks the value. `board.get` gives `T?`.
- Without the declared type, `board.open` is E047.
- `board.keys` MUST return the visible text keys in ascending UTF-8 byte order.
- Insertion, replacement, deletion and reinsertion MUST NOT change the ordering rule.

**S-MEM-15** (R-MEM-6) `board.get_or_make(b, key, make)` MUST run `make` at most once per key at a time. Other callers MUST wait for that result. A failed `make` MUST NOT be stored.

**S-MEM-16** (R-MEM-6, R-CON-5) When rounds of one `cap` loop write the same blackboard key, the write from the highest round number MUST win. So the result does not depend on timing.

### 10.1 Memory boundaries and zero storage

```prpl
use `std/mem`

let result = mem.limit(1_000_000, () => grow(50))
if result is MemoryError.Full(needed, limit) {
    print(`out of memory: {needed} more bytes, limit {limit}`)
}
```

**S-MEM-17** (R-MEM-11) `spill = "none"` in `cluster.toml` is zero-storage mode. Memory never goes to disk. The mode needs a `budget`, or the result is E045. The bytes alive in all tasks together MUST stay within the budget.

**S-MEM-18** (R-MEM-11) `mem.limit(bytes, f)` runs `f` inside a memory boundary. Its type is `T or MemoryError`, where `f` gives `T`.

- The boundary gives `MemoryError.Full(needed, limit)` when its bytes would pass `bytes`. It does the same when the program would pass its budget.
- The innermost boundary that is passed gives the error.
- The memory of the boundary is freed in one step. The `defer` lines inside it run.
- `mem.limit` also works outside zero-storage mode, as a limit for one task.

**S-MEM-19** (R-MEM-11) Each `cap` round and each generator runs inside the boundaries of the code that started it. Rounds that run at the same time hold their memory at the same time. When one round runs out, the loop stops as in S-CON-6, and the error goes to the boundary.

- A value that a round or a generator yields moves to the task that receives it. It stays counted.
- In a `for` loop over a generator, each item lives in the scope of its own round. It is freed when the round ends, unless the code keeps it.

**S-MEM-20** (R-MEM-11) In zero-storage mode, work that can grow MUST run inside a boundary. Such work is a `cap` loop, a call to a generator, or a recursive call, directly or through other functions. The checker looks at the top-level statements, `main`, and the tests. Growing work outside `mem.limit` there is E046.

**S-MEM-21** (R-MEM-11) An allocation outside every boundary that passes the budget is fault F008. By S-MEM-20, only work that cannot grow runs outside boundaries. So F008 means the budget is too small for that fixed part.

### 10.2 Ring queues and values that pile up in loops

```prpl
use `std/queue`

type Reading = { t: float, value: float }

let recent: Ring<Reading> = queue.ring(100)
for i in 0..1_000_000 {
    queue.push(recent, { t: float(i), value: 0.5 })
}
```

**S-MEM-22** (R-MEM-13) `queue.ring(n)` makes a ring queue with `n` slots. Its type comes from the declared type, as `Ring<T>`.

- `T` MUST have a fixed size: numbers, `bool`, enums without data, and records or sized arrays of them. Other types are E048.
- `queue.push(r, v)` copies `v` into a slot. When the ring is full, the oldest value is overwritten and given back as `T?`.
- `queue.pop(r)` gives the oldest value as `T?`. `queue.len(r)` gives the number of values. `queue.items(r)` gives a new list, oldest first.
- Each slot is counted once, when it is first filled. After that, a push MUST NOT use more memory.
- A size below 1 is fault F005.

**S-MEM-23** (R-MEM-13) A `let mut` made outside a loop can get a new list or record in each round. By S-MEM-5, the region keeps every old value. This is warning W003. The fix says to use a ring for fixed-size values, or `for ... yield` for the others.

---

## 11. Execution

**S-EXE-1** (R-EXE-1) A function that can wait MUST compile to a state machine. A function that never waits MUST use the machine stack.

**S-EXE-2** (R-EXE-1) A trampoline loop on each worker thread MUST run task state machines.

**S-EXE-3** (R-CON-1) The compiler MUST find which functions can wait. A function value stored in a variable counts as one that can wait.

**S-EXE-4** (R-L3-2) C functions MUST run on a borrowed thread stack. They MUST NOT pause a task.

**S-EXE-5** (R-EXE-2) The runtime MAY move a paused task to disk. `@checkpoint` MUST save a task on its schedule. `prpl resume` MUST continue it.

**S-EXE-6** (R-EXE-3) Code MUST NOT name cores, GPUs, or machines. Only `cluster.toml` places work. The grammar has no syntax for them.

---

## 12. Level 3

**S-L3-1** (R-TYP-1) The signed sizes are `i8`, `i16`, `i32`, `i64`, `i128`, `i256` and `isize`. Unsigned sizes are `u8`, `u16`, `u32`, `u64`, `u128`, `u256` and `usize`. Floating-point sizes are `f16`, `bf16`, `f32` and `f64`. The width of `isize` and `usize` is the target pointer width. Prefixed 64-bit literals can have their high bit set. Direct assignment or conversion to `u64` or a wider integer keeps their unsigned magnitude. A negative decimal value still has to fit the destination range.

**S-L3-2** (R-TYP-1) `std/bits` gives `wrap_add`, `wrap_sub`, `wrap_mul`, `add_carry`, `sub_borrow`, and `mul_wide`. They MUST NOT fault on overflow.

**S-L3-3** (R-L3-1) `sizeof(T)` and `offsetof(T, field)` MUST be known at compile time. Every index MUST be checked. A bad index faults with F003.

**S-L3-4** (R-L3-2) `extern fn` declares a C function. It needs `@allow_unsafe` and the `ffi` capability.

**S-L3-9** (R-L3-2) A call to an `extern fn` MUST cost no more than a C call.

**S-L3-5** (R-L3-3) `@gpu fn` compiles to SPIR-V or PTX. Its body MUST NOT allocate, do I/O, call itself, or wait. Otherwise error E022.

**S-L3-6** (R-L3-3) `gpu.run(kernel, n, args...)` runs the kernel for `i` from 0 to `n - 1`. It pauses the calling task until the GPU finishes.

**S-L3-7** (R-L3-4) `@stage("name")` places a function on the nodes that `cluster.toml` names. A call from another stage MUST add `NodeError` to its error type.

**S-L3-8** (R-L3-4) The transport MUST prefer shared memory, then GPU links, then RDMA, then TCP.

---

## 13. Compliance and security

**S-CMP-1** (R-CMP-1) Every gate has the setting `"off"`, `"warn"`, or `"error"`.

**S-CMP-2** (R-CMP-2) The gates and their defaults per level:

| Gate | Level 1 | Level 2 | Level 3 |
|---|---|---|---|
| `format` | off | warn | error |
| `max_fn_lines` | off | 60 | 50 |
| `max_complexity` | off | 12 | 10 |
| `max_nesting` | off | 4 | 3 |
| `mutation` | off | warn | error |
| `taint` | warn | error | error |
| `secrets` | error | error | error |
| `weak_crypto` | error | error | error |
| `capabilities` | off | error | error |
| `max_escape_hatches` | none | 10 | 3 |

**S-CMP-3** (R-CMP-2) Complexity is 1, plus 1 for each `if`, `for`, `else if`, `&&`, `||`, and `or` action.

**S-CMP-4** (R-CMP-2) With `mutation = "error"`, every `let mut` and `mut` parameter MUST be inside a declaration with `@allow_mutation`. Otherwise error E018.

**S-CMP-5** (R-CMP-3) Every `@allow_mutation`, `@allow_unsafe`, and `@ignore_metric` counts as one escape hatch. Too many MUST give error E019.

**S-CMP-6** (R-SEC-2) `secrets` and `weak_crypto` MUST NOT have escape hatches.

**S-SEC-1** (R-SEC-1) Values from these sources are tainted: `read`, `read_line`, `env`, program arguments, `http` requests and responses, database results.

**S-SEC-2** (R-SEC-1) Taint flows through fields, indexes, text interpolation, function results, and `as`.

**S-SEC-3** (R-SEC-1) The sinks are `db.query`, `os.exec`, file paths for writing, and HTML output. A tainted value at a sink MUST give error E016.

**S-SEC-4** (R-SEC-1) Taint clears only through safe functions: `db.query_with` parameters, `os.run` argument lists, `fs.safe_path`, `html.escape`.

**S-SEC-5** (R-SEC-2) `prpl sec` MUST find likely secrets in code. It MUST ban MD5, SHA-1, DES, RC4, and ECB mode.

---

## 14. Verification and tests

**S-VER-1** (R-VER-1) ``prove `name` { }`` states a property. `any()` gives any value of its declared type. `assume` limits the values. `assert` states the fact.

**S-VER-2** (R-VER-1) `prpl prove` MUST lower each block to SMT-LIB and check that some input meets the assumptions. Impossible assumptions give `UNREACHABLE`. Without a reachable assertion, report `EMPTY`. Unsupported expressions give `UNKNOWN` with the source line. A real counterexample gives `FAILED`. Each of these results fails the command.

**S-VER-3** (R-VER-1) `int` and sized integers MUST use bit-vectors of their exact input width. Reading a smaller integer extends it to `int` according to its declared sign. Limits apply in addition to the declared width. An input whose domain cannot be represented gives `UNKNOWN`. A counterexample MUST use values from the declared domain.

**S-VER-4** (R-VER-1) The default loop bound is 8 rounds. `@bound(n)` changes it. After checking the prefix, the solver MUST check whether a reachable loop can run another round. Report `PROVED` only for a complete proof. When more rounds are possible and no counterexample was found, report `BOUNDED` with the checked limit. This fails the command unless `--accept-bounded` is given. That flag never changes the reported result or the count of proofs.

**S-VER-5** (R-VER-1) A counterexample MUST be printed in plain English with the concrete values.

**S-VER-6** (R-VER-2) The core rules are proven in `proofs/`. P1 to P5 are listed in section 17.

**S-TST-1** (R-TST-1) ``test `name` { }`` runs on the real runtime. A failed `assert` fails the test. A trial that exceeds its time limit fails with F006. The default is 30 seconds. `--timeout-ms` selects a positive limit in milliseconds.

**S-TST-2** (R-TST-2) In a `test`, `any()` gives random values that obey the type's limits and checks. The test MUST run 100 times with a fixed seed unless a trial fails. A failing property MUST report the seed and input values. `--seed` replays the trial. A type for which the generator cannot construct a legal value fails explicitly.

**S-TST-3** (R-MEM-5) `prpl test` MUST run every test in both memory backends. It MUST fail if their outputs, faults or snapshot results differ, including on failing trials. The default runner compiles test bodies with C11. `--vm` selects the interpreter. Both MUST use the same cases and generated inputs. `--json` includes trial counts and engine and memory backend identities.

**S-TST-4** (R-TST-3) A test file name ends with `_test.prpl`. A directory selects those files in filename order and excludes nested packages. A file selects its own tests. The runner warns if a selected file or directory has no tests. A test is a unit test, unless `@integration` or `@e2e` marks it.

**S-TST-7** (R-TST-10) ``test `name` for c in cases { }`` runs the body once for each case. Each case is its own test, with its own name and result. The name MAY use the case, like `` `apply {c.label}` ``. Empty tables and duplicate expanded names in a package are E042. `--filter` selects an exact expanded name after validation.

**S-TST-8** (R-TST-10) A factory makes test data. In a typed `let`, ``{ ...any(), name: `Tea` }`` starts with a valid random value of that type. The named fields replace the generated fields. The test runs 100 times, as in S-TST-2.

**S-TST-9** (R-TST-11) `testing.snapshot(value)` compares a value with its saved form in `__snapshots__/`.

- A changed value fails the test and shows a diff. The runner saves pending snapshots only after a passing suite.
- `prpl test --update` saves the new value. `--ci` fails when a snapshot is missing.
- Values are saved in PRPL's printed form, one file per test file.

**S-TST-10** (R-TST-12) `std/testing` also gives `tempdir()`, `mock(url, body, status)`, `mock_down(url)`, and `run(path, options)`.

- `tempdir()` makes an empty folder. It is deleted when the test ends.
- `mock` gives `http.get` a fixed answer in this test only.
- `run` runs a program of the package like a user does. It gives `exit`, `stdout`, and `stderr`.

**S-TST-11** (R-TST-12) A tier says what a test may touch.

- A unit test MUST NOT use files, databases, programs, or the network. A mocked network is allowed. A breach fails the test with fault F007.
- `@integration` allows files and services. `@e2e` also allows `testing.run`.
- A direct call that breaks the tier is E043 before the tests run.

**S-TST-12** (R-TST-12) `prpl test --tier unit|integration|e2e` runs one tier. The report counts the tests of each tier.

**S-TST-13** (R-TST-13) Mutation tests MAY skip a place, but only with a reason.

- `@mutate_skip("reason")` on a function skips its whole body.
- A `// mutate: skip "reason"` comment skips every change on its line. Alone on a line, it skips the next line.
- `[[mutation.exclude]]` in pkg.toml names a file, a line, and a reason.
- A skip without a reason is E044. The report lists each skipped change with its reason.

**S-TST-14** (R-TST-12, R-TST-5) A program that `testing.run` starts MUST use the active mutant of `prpl mutate`. It MUST also report the lines it ran to `prpl test --coverage`. So end-to-end tests count.

**S-TST-5** (R-TST-4) `prpl test --coverage` MUST print how many statements in the package ran. It MUST list each line that never ran. Test files do not count. The `[compliance]` minimum `min_coverage` applies with or without `--coverage`. A result below the minimum, or no measurable statements at a positive minimum, is E040.

**S-TST-6** (R-TST-5) `prpl mutate` MUST make small changes to the code under test, one at a time. It then runs every test against each change.

- A change swaps a comparison or a math sign. Or it flips `true` and `false`. Or it adds 1 to a whole number. Or it removes one statement.
- A change is killed when a test fails. A change that loops forever is killed by fault F006.
- `prpl mutate` MUST print each change that survived, with its file and line, and the score.
- The minimum is the larger of `--min` and `min_mutation_score` in `[compliance]`. A lower score, no mutants at a positive minimum, or a failing or empty baseline suite gives E041.

A surviving change is a gap in the tests, or a change that gives the same result. People decide which one it is.

### 14.1 Docs from tests

These rules make the docs a product of passing tests. A page cannot claim what no test shows.

```mermaid
graph LR
    T["test with @doc and /// text"] --> R["prpl doc runs every test"]
    R -->|"all pass"| P["pages, indexes, book.md, kb.json"]
    R -->|"one fails"| N["no pages written"]
    K["kb.toml: section order"] --> P
```

**S-KB-1** (R-TST-6) A test becomes a page when it has `@doc("path")`. Each part of the path is two digits, a dash, and lowercase words, like `"03-loops/02-count"`. Otherwise the result is E038.

**S-KB-2** (R-TST-6, R-DOC-1, R-PER-1) The `///` lines right above the test are the page text, in Markdown. The first line MUST be a `#` heading, the page title. Each sentence MUST have at most 20 words. Otherwise the result is E039.

**S-KB-3** (R-TST-6) `prpl doc` MUST run every test of the package in both backends first. When one test fails, it MUST write no pages and exit with code 1.

**S-KB-4** (R-TST-6) A page MUST show, in this order: the title, the text, the recipe, the helpers, the output, and a footer.

- The recipe is the exact text of the test, without the `@doc` line.
- The helpers are the functions and types of the same file that the test uses, directly or not. Test data factories appear here.
- The output is the exact text that the test printed.
- The footer names the test, its file and line, and a fingerprint. The fingerprint is the first 12 hex digits of a SHA-256 over the recipe, the helpers, and the output.

**S-KB-5** (R-TST-6) `kb.toml` in the package folder MUST give a title to every folder of the book under `[sections]`. A missing title is E037. Two pages MUST NOT share a path, or a number in one folder. Otherwise the result is E038.

**S-KB-6** (R-TST-6, R-PER-2) `prpl doc` MUST write these files to `docs/`, or to the folder that `--out` names:

- one Markdown file per page, with links to the page before and after it,
- one `index.md` per folder, with its children in number order,
- `index.md` at the top, with a Mermaid diagram of the sections,
- `book.md`, the whole book in reading order, for people,
- `kb.json`, the same content as data, for tools and language models.

It MUST delete other `.md` and `.json` files in that folder.

**S-KB-7** (R-TST-6) `prpl doc --check` MUST exit with code 1 when a file on disk differs from what `prpl doc` would write. It MUST list each such file.

**S-KB-8** (R-TST-6) The same source MUST give the same bytes. The pages hold no dates and no times.

---

## 15. Tools and contracts

**S-TOOL-1** (R-TOOL-1, R-TOOL-4) One program, `prpl`, MUST provide every command below.

| Command | Contract |
|---|---|
| `prpl run file.prpl` | Runs the file. Exit code 0, 1 for `exit "msg"`, 2 for a fault, 3 for a compile error. |
| `prpl test` | Runs tests. Exit code 0 when all pass. |
| `prpl prove` | Runs `prove` blocks. Exit code 0 when all are proved. |
| `prpl check --json` | Prints a JSON list of diagnostics, as in S-TOOL-2 |
| `prpl fix` | Applies the patches from `check` |
| `prpl ast --json` | Prints the AST with metadata, as in S-TOOL-3 |
| `prpl fmt --check` | Exit code 0 when the file is canonical |
| `prpl sec` | Prints taint, secret, crypto, and escape-hatch findings |
| `prpl build --profile` | Prints tasks, region peaks, and time per function |
| `prpl test --coverage` | Also prints statement coverage, as in S-TST-5 |
| `prpl mutate` | Runs mutation tests, as in S-TST-6 |
| `prpl doc` | Writes the book from passing tests, as in section 14.1 |
| `prpl shake` | Lists the declarations that the build leaves out, as in S-TOOL-6 |

**S-TOOL-2** (R-TOOL-3) A diagnostic MUST have: `code`, `file`, `line`, `message`, `why`, and `fix`. `fix` MAY have `patch`, a list of `{ line, replace, with }`.

**S-TOOL-6** (R-TOOL-7) `prpl shake` MUST list each function and type that no root reaches. The roots are the top-level statements, `main`, and the tests of the entry package. For a library, the roots are its exported names. `--no-tests` leaves the tests out. The compiler MUST leave these declarations out of the build.

**S-TOOL-3** (R-TOOL-2, R-GEN-2) Each function node in `prpl ast --json` MUST have `meta` with: `lines`, `complexity`, `nesting`, `mutations`, `allocations`, `taint`, `errors`, `waits`, and `escape_hatches`.

**S-TOOL-4** (R-TOOL-5) `llms.txt` MUST teach Levels 1 and 2 in under 4,000 tokens.

---

## 16. Diagnostics catalog

**S-DIA-1** (R-DOC-1) Every message has three parts: what failed and where, why, and one exact fix.

**S-DIA-2** (R-TOOL-3) An implementation MUST use these codes.

| Code | Meaning | Rule |
|---|---|---|
| E001 | Syntax error, including a reserved word used as a name | S-LEX-3, S-SYN-4 |
| E002 | Unknown name, or a private name of another package | S-PKG-3, S-FN-4 |
| E003 | A value without `mut` is changed | S-VAL-3 |
| E004 | A `cap` loop changes an outside value | S-CON-4 |
| E005 | Wrong type, or an optional used without a check | S-TYP-12 |
| E006 | A result that can fail is used without `or` or `is` | S-ERR-5 |
| E007 | A function can end without `return` | S-SYN-7 |
| E008 | Not every choice of an enum is handled | S-CTL-6 |
| E009 | `int / int` | S-TYP-4 |
| E010 | `int` and `float` mixed | S-TYP-3 |
| E012 | Units do not match | S-TYP-29 |
| E013 | Circular import | S-PKG-10 |
| E014 | Two declarations or imports bind the same name in one scope | S-VAL-1, S-PKG-7 |
| E015 | A capability is missing | S-PKG-27 |
| E016 | Tainted data reaches a sink | S-SEC-3 |
| E017 | A gate limit is exceeded | S-CMP-2 |
| E018 | `mut` needs `@allow_mutation` | S-CMP-4 |
| E019 | Too many escape hatches | S-CMP-5 |
| E021 | A decorator that repeats a call needs `@idempotent` | S-DEC-7 |
| E022 | A GPU kernel allocates, does I/O, or calls itself | S-L3-5 |
| E030 | A feature needs a higher level | S-LVL-3 |
| E031 | `skip` or `stop` outside a loop | S-CTL-9 |
| E032 | `yield` outside a generator or a loop used as a value | S-CON-8 |
| E033 | A dependency hash does not match the lock file | S-PKG-17 |
| E034 | A statement outside the entry file | S-PKG-4 |
| E035 | A secret in the code | S-SEC-5 |
| E036 | Weak crypto | S-SEC-5 |
| E037 | A book folder has no title in `kb.toml`, or `kb.toml` is missing | S-KB-5 |
| E038 | A doc path has the wrong form, or two pages share a path or number | S-KB-1, S-KB-5 |
| E039 | A doc page has no title, or a sentence is too long | S-KB-2 |
| E040 | Coverage is below `min_coverage` | S-TST-5 |
| E041 | The mutation score is below the minimum, or a test fails before any change | S-TST-6 |
| E042 | Two cases of one test have the same name | S-TST-7 |
| E043 | A test breaks its tier with a direct call | S-TST-11 |
| E044 | A mutation skip has no reason | S-TST-13 |
| E045 | A wrong section, key, or value in `cluster.toml` | S-SET-1 |
| E046 | Work that can grow runs outside a memory boundary in zero-storage mode | S-MEM-20 |
| E047 | A board or ring without the declared type of its values | S-MEM-14, S-MEM-22 |
| E048 | A ring of values that can grow, such as text or lists without a size | S-MEM-22 |
| W002 | A library memory hint that the program does not follow | S-SET-4 |
| W003 | A loop keeps giving a `let mut` from outside it a new list or record | S-MEM-23 |

Example messages:

```text
E003: count cannot change (line 4)
You made count with let. A let value stays the same.
Fix: on line 2, write let mut count = 0
```

```text
E004: total cannot change here (line 5)
Rounds of a cap loop run at the same time.
Fix: yield each value from the loop, then add them with sum.
```

```text
E016: tainted data reaches a database query (line 6)
The value id comes from the network. It can contain SQL.
Fix: use db.query_with and pass id in the list of values.
```

---

## 17. Proofs

**S-PRF-1** (R-VER-2) The file `proofs/README.md` lists each proof, its tool, and its status.

| ID | Statement | Rules |
|---|---|---|
| P1 | A well-typed core program never reaches a stuck state. Results have their declared types. | S-TYP-12, S-ERR-5, S-VAL-3 |
| P2 | A `cap` loop body that writes no outside value gives the same results and store in every order. | S-CON-4, S-CON-5 |
| P3 | Under the outward-reference rule, freeing a scope never leaves a live reference to freed memory. | S-MEM-4, S-MEM-5, S-MEM-6 |
| P4 | A fixed-tree sum depends only on the values, not on the workers. A chunked `int` sum equals the sequential sum. | S-CON-9 |
| P5 | A well-typed core program never passes a tainted value to a sink, and never ignores an error. | S-SEC-3, S-ERR-5 |

---

## 18. Conformance

**S-CNF-1** (R-TST-9) An implementation conforms when it passes every test in `conformance/`.

**S-CNF-2** (R-TST-9) Each test file names the rules it covers in a first-line comment: `// covers: S-VAL-3`.

**S-CNF-3** (R-TST-9) A test file ends with its expected result in comments: `// expect: output` lines, `// expect-error: E003`, or `// expect-fault: F001`.

**S-CNF-4** (R-TST-9) An implementation MUST pass the same kinds of gates that it enforces on PRPL code:

- unit, integration, and end-to-end tests, with docs built from them as in section 14.1,
- line coverage, with a minimum,
- mutation tests, with the score published,
- SAST, lint, format, and dead-code checks.

`quality/vm_quality.py` and `quality/mutate_vm.py` run these gates on the VM.

**S-CNF-5** (R-CHK-1) A conformance test that expects a static error MUST also get it from `prpl check`, which runs no code. When the VM finds a checker error while running, it MUST exit with code 4. Code 4 means a bug in the checker.

---

## Appendix A: Built-in functions

| Group | Names |
|---|---|
| Output | `print` |
| Files | `read`, `read_line`, `write`, `write_csv`, `open`, `create`, `close` |
| Numbers | `abs`, `sqrt`, `round`, `floor`, `min`, `max`, `div`, `float`, `int` |
| Lists and streams | `len`, `sum`, `mean`, `map`, `filter`, `take`, `collect`, `first`, `sort`, `upper`, `lower`, `range` |
| Results | `is_ok` |
| Tests and proofs | `assert`, `any`, `assume` |
| System | `env`, `now`, `now_ms`, `sleep` |
| Level 3 | `sizeof`, `offsetof`, `alloc_bytes` |
| Arrays | `matmul` |

## Appendix B: Glossary

| Word | Meaning |
|---|---|
| Blackboard | A shared, versioned map for long-lived data |
| Canonical form | The one formatted way to write code |
| Capability | A power that a package declares, such as network access |
| Escape hatch | A decorator with a reason that relaxes one rule |
| Fault | A bug that stops a task |
| Gate | A compliance rule that the compiler checks |
| Identity | A package name plus its major version |
| Region | The memory that one task owns |
| Scope | The part of a region that one block owns |
| Sink | A place where data has an effect |
| Taint | A mark on data from outside the program |
| Task | A unit of work with its own region |
