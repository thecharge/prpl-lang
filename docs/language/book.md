# PRPL Language Book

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

# Chapter 2: Variables, Functions, and Template Literals
PRPL uses `let` for immutable bindings by default.
There is no `const` keyword because `let` is already immutable.
Add `mut` only when a binding must change later.

## String and Template Literals
PRPL supports three text forms with `{expr}` interpolation and backslash escapes.
- Double-quoted `"hello {name}"` for single-line text.
- Backtick template `` `line 1\nline 2 with "quotes"` `` for multiline text and unescaped quotes.
- Triple-quoted `"""..."""` for long literal blocks.

Escape `{`, `` ` ``, `"`, and `\` with a leading backslash `\`.

## Checked Arithmetic
Whole-number math checks overflow on every step and traps `F002`.
Use `div(a, b)` for integer division because `/` is for floats only.

```prpl
test "Variables and Backtick Template Literals" {
    let lang = "PRPL"
    let version = 1
    let card = `Language: "{lang}" v{version}
Quotes: 'single' and "double" work without escaping
Literal braces: \{escaped\} and \`tick\``
    assert(card.contains("PRPL"), "template embeds variables")
    assert(card.lines.len == 3, "template keeps three lines")
    print(card)
}
```

Output:

```text
Language: "PRPL" v1
Quotes: 'single' and "double" work without escaping
Literal braces: {escaped} and `tick`
```

Verified test: `Variables and Backtick Template Literals` (`94b193b0958d`).

# Chapter 3: Core Types and Day-1 Attributes
PRPL separates integers, floats, text, lists, records, and external data strictly.
Every core type exposes built-in attributes and methods from day one.

## Core Types Reference
| Type | Examples | Key Attributes and Methods |
| --- | --- | --- |
| `int` | `42`, `-7`, `0xff` | `.abs`, `.is_even`, `.is_odd`, `.sign`, `.min()`, `.max()`, `.clamp()`, `.to_float()`, `.to_text()` |
| `float` | `3.14`, `-2.5` | `.abs`, `.floor`, `.ceil`, `.round`, `.is_finite`, `.sqrt()`, `.clamp()`, `.to_int()`, `.to_text()` |
| `bool` | `true`, `false` | `.to_int()`, `.to_text()` |
| `text` | `"hi"`, `` `multi` `` | `.len`, `.byte_len`, `.is_empty`, `.chars`, `.lines`, `.upper()`, `.lower()`, `.trim()`, `.split()`, `.replace()`, `.contains()`, `.starts_with()`, `.ends_with()`, `.slice()` |
| `T[]` | `[1, 2, 3]` | `.len`, `.is_empty`, `.first`, `.last`, `.map()`, `.filter()`, `.reduce()`, `.find()`, `.some()`, `.every()`, `.slice()`, `.take()`, `.drop()`, `.chunk()`, `.reverse()`, `.sort()`, `.unique()`, `.flatten()`, `.contains()`, `.index_of()`, `.push()`, `.concat()`, `.join()`, `.sum()`, `.min()`, `.max()`, `.enumerate()`, `.zip()` |
| `record` | `{ a: 1, b: 2 }` | `.keys`, `.values`, `.len`, `.entries()`, `.has()`, `.get()`, `.merge()` |
| `Data` | `read("f.csv")` | Opaque untrusted input that must pass through `as T` |
| `Ring<T>` | `mem.ring(8)` | Fixed-size circular buffer with flat memory |
| `Board<T>` | `board.new()` | MVCC key-value board for safe parallel sharing |

## Verified Core Type Operations
Every method below returns a new value without mutating inputs.

```prpl
test "Core Types and Day-1 Attributes" {
    let n = -7
    let f = -3.7
    let s = "  Hello PRPL  "
    let rec = { name: "Ada", role: "engineer" }

    assert(n.abs == 7 && n.is_odd && n.clamp(-5, 5) == -5, "int attributes work")
    assert(f.floor == -4 && f.ceil == -3 && 9.0.sqrt() == 3.0, "float attributes work")
    assert(s.trim().upper() == "HELLO PRPL", "text methods chain cleanly")
    assert(rec.has("name") && rec.len == 2, "record attributes work")
    assert(rec.merge({ city: "London" }).len == 3, "record merge returns updated copy")

    print("int={n.abs} float={f.round} text={s.trim().lower()} keys={rec.keys}")
}
```

Output:

```text
int=7 float=-4 text=hello prpl keys=["name", "role"]
```

Verified test: `Core Types and Day-1 Attributes` (`bcbd9b6d1bf0`).

# Chapter 4: Arrays, Slicing, and Destructuring
Lists combine Python-style negative indexing with TypeScript-style destructuring.

## Indexing and Slicing Forms
| Syntax | Meaning | Example on `[10, 20, 30, 40, 50]` |
| --- | --- | --- |
| `arr[1]` | Single element (0-based) | `20` |
| `arr[-1]` | Negative index from end | `50` |
| `arr[1:3]` | Half-open colon slice | `[20, 30]` |
| `arr[0..3]` | Half-open range slice | `[10, 20, 30]` |
| `arr[1...2]` | Inclusive range slice | `[20, 30]` |
| `arr[-2:]` | Last two elements | `[40, 50]` |
| `arr[:-1]` | All except the last element | `[10, 20, 30, 40]` |

## Nested Record and Array Destructuring
Destructure flat records, renamed nested fields, arrays with `...rest`, and mixed structures.
Use `_` to skip unwanted elements cleanly.
Rest patterns work at the start, middle, or end of a list pattern.

```prpl
test "Arrays, Slicing, and Nested Destructuring" {
    let arr = [10, 20, 30, 40, 50]
    assert(arr[1] == 20 && arr[-1] == 50, "positive and negative indexing")
    assert(arr[1...2] == [20, 30], "inclusive range slice")
    assert(arr[0..3] == [10, 20, 30], "half-open range slice")
    assert(arr[-2:] == [40, 50], "negative open-ended slice")

    let doubled = arr.map((x) => x * 2).filter((x) => x >= 60)
    assert(doubled == [60, 80, 100], "functional array methods")

    let payload = {
        tag: "ok",
        meta: { nested_id: 99 },
        items: [1, 2, 3, 4, 5],
    }
    let { tag, meta: { nested_id: id }, items: [_, ...tail] } = payload
    let [head, ...mid, last] = arr

    assert(tag == "ok" && id == 99, "nested renamed record destructuring")
    assert(tail == [2, 3, 4, 5], "nested list destructuring with wildcard and rest")
    assert(head == 10 && mid == [20, 30, 40] && last == 50, "middle rest destructuring")

    print("id={id} tail={tail} mid={mid} doubled={doubled}")
}
```

Output:

```text
id=99 tail=[2, 3, 4, 5] mid=[20, 30, 40] doubled=[60, 80, 100]
```

Verified test: `Arrays, Slicing, and Nested Destructuring` (`0319902d2355`).

# Chapter 5: Typed Schemas and One-Pass Validation
Record types declare exact numeric bounds, text lengths, and default field values.
Outside files return opaque `Data` that cannot be used until validated with `as`.
The `as` operator validates JSON or CSV in one pass with field-path errors.

## Validation Pipeline
```mermaid
flowchart LR
    Raw["read(file) -> Data (Tainted)"] --> Cast["as Person[]"]
    Cast -->|Valid| Typed["Typed Person[]"]
    Cast -->|Invalid| Err["ValidationError handled by or"]
```

```prpl
test "Types and Data Validation" {
    let people = read("../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/data/people.csv") as Person[] or exit "missing people.csv"
    let mut adults = 0
    for p in people {
        let { name, age, city } = p
        if age >= 18 {
            adults += 1
            print("{name} ({city}) is {age}")
        }
    }
    assert(adults == 2, "two adults in sample")
    print("adults = {adults} / {people.len}")
}
```

Output:

```text
Ada (London) is 36
Chen (Taipei) is 41
adults = 2 / 4
```

Verified test: `Types and Data Validation` (`10d649f49c85`).

# Chapter 6: Explicit Error Handling and Control Flow
PRPL has no hidden exceptions or silent null crashes.
Handle fallible expressions right at the call site with `or`.

## Supported `or` Handlers
| Form | Effect on Failure |
| --- | --- |
| `expr or fallback` | Use the fallback default value |
| `expr or return err` | Return early from the current function |
| `expr or exit "msg"` | Print message to stderr and exit 1 |
| `expr or skip` | Skip to the next loop iteration |
| `expr or stop` | Break out of the current loop |

## Deterministic Loops
Loops run in strict deterministic order on both the VM and compiled native binaries.

```prpl
test "Explicit Error Handling and Loops" {
    let ok_val = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    assert(ok_val == 42, "valid input returns 42")
    assert(fallback == 0, "invalid bound returns safe fallback")

    let mut total = 0
    for n in 2..6 {
        total += square(n)
    }
    assert(total == 54, "sum of squares 2..5 is 54")
    print("ok={ok_val} fallback={fallback} total={total}")
}
```

Output:

```text
ok=42 fallback=0 total=54
```

Verified test: `Explicit Error Handling and Loops` (`f7055240a943`).

# Chapter 7: Zero-GC Memory, Concurrency, and Proofs
PRPL frees scoped regions in O(1) time with no garbage collector pauses.
Structured `cap` loops prevent data races statically at compile time.
Pure functions support automated SMT verification with `prove` blocks.

## Scoped Region Lifecycle
```mermaid
stateDiagram-v2
    [*] --> ScopeEnter: Enter block or mem.limit
    ScopeEnter --> Allocate: Bump-allocate in 64 KiB page
    Allocate --> Adopt: Return or yield promotes result
    Allocate --> ScopeExit: Normal exit, error, or defer unwind
    Adopt --> ScopeExit
    ScopeExit --> [*]: O(1) page reset
```

```prpl
test "Zero-GC Memory and Proofs" {
    let a = clamp_zero(-12)
    let b = clamp_zero(9)
    assert(a == 0, "negative clamps to zero")
    assert(b == 9, "positive stays unchanged")
    print("clamped: {a}, {b}")
}
```

Output:

```text
clamped: 0, 9
```

Verified test: `Zero-GC Memory and Proofs` (`aee3a84f5ed0`).

