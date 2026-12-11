# PRPL Language Specification, Draft 6 (Normative)

> Intuition follows form. Form follows function.

## 0. About this specification

**S-DOC-1** (R-DOC-2) This document is normative. A conforming implementation MUST follow every rule marked with an ID.

**S-DOC-2** (R-DOC-2) "MUST" means required. "SHOULD" means strongly recommended. "MAY" means allowed.

**S-DOC-3** (R-DOC-1) Every sentence in this spec, in error messages, and in `llms.txt` MUST have 20 words or fewer.

**S-DOC-4** Each rule names the requirements it serves, such as (R-SYN-4). `REQUIREMENTS.md` lists them.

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

**S-LEX-2** A comment starts with `//` and runs to the end of the line.

**S-LEX-3** (R-GEN-1) These 27 words are reserved. A reserved word used as a name MUST give error E001.

`as` `cap` `defer` `else` `enum` `exit` `export` `extern` `false` `fn` `for` `if` `in` `is` `let` `mut` `null` `or` `prove` `return` `skip` `stop` `test` `true` `type` `use` `yield`

**S-LEX-4** These words are special in one place only, and MAY be names: `auto`, `check`, `_`.

**S-LEX-5** A name matches `[a-zA-Z_][a-zA-Z0-9_]*`. A record field MAY use a reserved word as its name.

**S-LEX-6** Number literals:

| Form | Example | Type |
|---|---|---|
| Decimal | `42`, `1_000` | `int` |
| Hex | `0xFF` | `int` |
| Binary | `0b1010` | `int` |
| Fraction | `3.14`, `6.02e23` | `float` |
| With a unit | `9.81<m/s^2>` | `float` with that unit |

**S-LEX-7** (R-SYN-10) Text literals use double quotes. `{expr}` inside text inserts a value. `\{` is a literal brace. `"""` starts and ends text over many lines.

**S-LEX-8** The lexer MUST take the longest match.

---

## 2. Syntax

**S-SYN-1** (R-SYN-3) The file `prpl.gbnf` is the normative grammar of canonical PRPL.

**S-SYN-2** (R-SYN-2) `prpl fmt` MUST print canonical form. `prpl fmt --check` MUST fail when a file is not canonical.

**S-SYN-3** (R-SYN-2) The compiler SHOULD accept other spacing. It MUST then suggest `prpl fmt`.

**S-SYN-4** (R-SYN-1) One statement goes on one line. Semicolons MUST give error E001.

**S-SYN-5** A statement continues on the next line only in these cases:

1. The line ends inside `( )`, `[ ]`, or `{ }`.
2. The line ends with a binary operator.
3. The next line starts with `|>`.

**S-SYN-6** `else` MUST be on the same line as the closing brace before it.

**S-SYN-7** (R-SYN-9) A function with a return type MUST end every path with `return`, `exit`, or a fault. Otherwise error E007.

### 2.1 Operators

**S-SYN-8** Operators bind in this order, tightest first:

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

**S-SYN-9** Comparisons MUST NOT chain. `a < b < c` MUST give error E001.

**S-SYN-10** Operands MUST be evaluated from left to right. `&&` and `||` MUST skip the right side when the left side decides the result.

---

## 3. Types

### 3.1 Basic types

**S-TYP-1** (R-TYP-1) The basic types are `int`, `float`, `text`, `bytes`, `bool`, and `void`.

**S-TYP-2** (R-TYP-1) `int` is a signed 64-bit whole number. `float` is an IEEE 754 64-bit number.

**S-TYP-3** (R-GEN-3) PRPL MUST NOT convert numbers implicitly. Mixing `int` and `float` in one operation MUST give error E010. The exponent of `^` MAY be an `int`.

**S-TYP-4** (R-GEN-3) `int / int` MUST give error E009. `div(a, b)` divides whole numbers and rounds toward zero.

**S-TYP-5** `float(n)` converts an `int` to a `float`. `round`, `floor`, and `int` convert a `float` to an `int`.

### 3.2 Compound types

**S-TYP-6** (R-TYP-2) A record type lists named fields: `{ name: text, age: int }`. Records are structural. Two record types with the same fields and field types are the same type.

**S-TYP-7** (R-TYP-2, R-MEM-8) A record without `@pack` or `@align` MUST compile to a C struct with natural alignment. A record with `@pack` or `@align` is a distinct type. It MUST NOT convert silently to another type.

**S-TYP-8** (R-TYP-3) `T[]` is a list. `T[N]` is a fixed array of exactly N items.

**S-TYP-9** (R-TYP-3) `A | B` is a union. `A & B` is an intersection. It has all fields of both records.

**S-TYP-10** (R-TYP-3) `enum Name { A(T1, T2), B }` declares choices. Code MUST name a choice with its enum: `Name.A(x, y)`.

**S-TYP-11** (R-TYP-4) `T?` holds a value of type `T` or `null`. A field `name?: T` and a parameter `name?: T` can be missing. Then they are `null`.

**S-TYP-12** (R-TYP-4) Using a `T?` value as a `T` without a check MUST give error E005. A check is `if x != null`, `x or default`, or `if x is T`.

**S-TYP-13** A field with `= value` has a default. Validation and record literals with a declared type MUST fill in the default.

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

**S-TYP-26** (R-TYP-8, R-GEN-2) The validator MUST read its input once. It MUST NOT allocate except for the result value.

**S-TYP-27** (R-SEC-1) `as` MUST NOT remove taint.

### 3.6 Units

**S-TYP-28** (R-TYP-9) `float<unit>` is a float with a physical unit. A unit is a product of base names with whole-number powers, such as `m/s^2`.

**S-TYP-29** (R-TYP-9) `+`, `-`, and comparisons MUST have equal units on both sides. Otherwise error E012.

**S-TYP-30** (R-TYP-9) `*` adds unit powers. `/` subtracts them. `^ n` multiplies them by `n`.

**S-TYP-31** (R-TYP-9) Units MUST cost nothing at run time in compiled code.

### 3.7 Arrays

**S-TYP-32** (R-TYP-10) `T[N, M]` is an array with a fixed shape. `_` is a size known only at run time.

**S-TYP-33** (R-TYP-10) Math operators work on each element. Broadcasting MUST follow NumPy rules.

**S-TYP-34** (R-TYP-10) `a[i, j]` reads one element. `a[lo:hi, :]` slices. `:` alone means the whole axis.

**S-TYP-35** (R-TYP-10) The checker knows the size of an axis from `T[N, M]` or from a list literal.

- When known sizes conflict in math, in `matmul`, or in a `let` with a type, the result is E005.
- A position outside a known axis is also E005.
- When a size is known only at run time, the VM checks it. A conflict there is fault F009.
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

**S-VAL-2** (R-SYN-5) `let mut name = expr` declares a value that can change.

**S-VAL-3** (R-SYN-4) Assigning to a value without `mut` MUST give error E003. The fix MUST be "add mut".

**S-VAL-4** (R-FN-2) Arguments pass by fixed reference. A value of 16 bytes or less SHOULD pass in registers.

**S-VAL-5** (R-SYN-5) A parameter `mut x: T` lets the function change the caller's value. The caller MUST pass a `let mut` value.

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

