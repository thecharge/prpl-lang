# PRPL Keywords and Syntax, Draft 6

This is the syntax on one page. `SPEC.md` is the normative definition. `prpl.gbnf` is the grammar.

## 1. The whole language in one look

```prpl
let name = `Ada`
let mut count = 0
count += 1

fn double(n: int): int {
    return n * 2
}

for i in 0..10 {
    print(`{i}`)
}

let people = read(`people.csv`) as Person[] or exit `Cannot read people.csv`

for p in people {
    if p.age < 18 {
        skip
    }
    print(p.name)
}
```

- `let` is the only way to declare a value. A value never changes.
- `let mut` declares a value that can change.
- `if` is the only way to choose. `is` looks inside enums and unions.
- `for` is the only loop.
- `or` handles errors and empty values.

## 2. Keywords

PRPL has 27 keywords. You cannot use them as names.

| Group | Keyword | Meaning | Form |
|---|---|---|---|
| Declare | `use` | Import a package | `use "std/http"` |
| Declare | `export` | Make a name public | `export fn ping(): bool { }` |
| Declare | `type` | Name a type | `type Point = { x: float, y: float }` |
| Declare | `enum` | Fixed choices with data | `enum Shape { Circle(float) }` |
| Declare | `fn` | A function | `fn add(a: int, b: int): int { }` |
| Declare | `extern` | A C function | `extern fn crc32(seed: u32): u32` |
| Declare | `let` | A value that never changes | `let name = "Ada"` |
| Declare | `mut` | Makes a value changeable | `let mut count = 0` |
| Flow | `if` | Choose by a condition | `if x > 0 { }` |
| Flow | `else` | The other choice | `} else { }` |
| Flow | `is` | Look inside an enum or a union | `if s is Shape.Circle(r) { }` |
| Flow | `for` | The only loop | `for x in items { }` |
| Flow | `in` | Names the items of a loop | `for x in items { }` |
| Flow | `cap` | Run up to N items at the same time | `for x in items cap 8 { }` |
| Flow | `skip` | Go to the next item | `skip` |
| Flow | `stop` | Leave the loop | `stop` |
| Flow | `return` | Give the result of a function | `return a + b` |
| Flow | `exit` | End the program with a message | `exit "Cannot start"` |
| Flow | `yield` | Give one value and continue | `yield x` |
| Flow | `defer` | Run when the block ends | `defer close(f)` |
| Errors | `or` | Handle an error or `null` | `x or 8080` |
| Errors | `as` | Check outside data against a type | `raw as Person` |
| Check | `test` | A test block | `test "name" { }` |
| Check | `prove` | A proof block | `prove "name" { }` |
| Value | `true` | True | `true` |
| Value | `false` | False | `false` |
| Value | `null` | No value | `null` |

## 3. Loops

`for` is the only loop.

| You want | Write |
|---|---|
| Count from 0 to 9 | `for i in 0..10 { }` |
| Each item of a list | `for x in items { }` |
| Each item, up to 8 at the same time | `for x in items cap 8 { }` |
| Each item, as many at once as the machine allows | `for x in items cap auto { }` |
| Repeat while a condition is true | `for count < 10 { }` |
| Repeat forever | `for { }` |
| Go to the next item | `skip` |
| Leave the loop | `stop` |

```prpl
for i in 0..10 {
    print(`{i}`)
}

for url in urls cap 8 {
    let page = http.get(url) or skip
    print(`{url}: {len(page.body)}`)
}

let mut tries = 0
for tries < 3 {
    tries += 1
}

for {
    let line = read_line() or stop
    if line == `quit` {
        stop
    }
    print(line)
}
```

- `0..10` counts 0, 1, 2, and so on, up to 9.
- A loop with `cap` waits for all items before the next line runs.
- A loop with `cap` cannot change an outside `let mut` value.

A loop can give values. Put `yield` inside, and use the loop as a value:

```prpl
let sizes = for url in urls cap auto {
    let page = http.get(url) or skip
    yield len(page.body)
}
let total = sum(sizes)
```

## 4. Choosing with `if` and `is`

`if` is the only way to choose. `is` checks which choice an enum or a union holds. It also names the data inside.

```prpl
enum Shape {
    Circle(float)
    Rect(float, float)
}

fn area(s: Shape): float {
    if s is Shape.Circle(r) {
        return 3.14159 * r ^ 2
    }
    if s is Shape.Rect(w, h) {
        return w * h
    }
}

fn describe(id: int | text): text {
    if id is int {
        return `number {id}`
    }
    return `name {id}`
}
```

- After `if s is Shape.Circle(r)`, the value `r` holds the radius.
- After each `if ... is`, the compiler knows which choices are left.
- The compiler checks that every choice is handled. A missing choice is an error that names it.

## 5. Errors and `or`

```prpl
enum LoadError {
    NotFound(text)
    BadData(text)
}

fn load_user(path: text): User or LoadError {
    let raw = read(path) or return LoadError.NotFound(path)
    let user = raw as User or return LoadError.BadData(path)
    return user
}

let user = load_user(`ada.json`)
if user is LoadError.NotFound(path) {
    exit `Missing file: {path}`
}
if user is LoadError.BadData(path) {
    exit `Bad data in {path}`
}
print(`Hello {user.name}`)
```

| Form | What happens on an error or `null` |
|---|---|
| `x or 8080` | Use the default value. |
| `x or return` | Leave the function. Pass the same error up. |
| `x or return LoadError.BadData(p)` | Leave the function with a new error. |
| `x or exit "message"` | Print the message and end the program. |
| `x or skip` | Go to the next loop item. |
| `x or stop` | Leave the loop. |

- `User or LoadError` means the function gives a `User` or a `LoadError`.
- `||` and `&&` are for true and false values. The word `or` is only for errors and `null`.

## 6. Values, mutation, destructuring, and spread

```prpl
let mut total = 0.0
total += 2.5

fn sort_in_place(mut xs: int[]) {
    xs = sort(xs)
}

let user = { name: `Ada`, role: `admin`, age: 36 }
let { name, age } = user
let { role: job, ...rest } = user
let [first, ...others] = [90, 85, 70]
let older = { ...user, age: user.age + 1 }
let all = [...others, 100]
```

- A `mut` parameter lets a function change the caller's value. The caller passes a `let mut` value.
- Every `mut` shows in `prpl ast`. At Level 3, each `mut` needs `@allow_mutation("reason")`.

## 7. Decorators

A decorator is a line that starts with `@`, before a declaration.

| Decorator | Level | Meaning |
|---|---|---|
| `@allow_mutation("reason")` | 3 | Allows `mut` when the mutation gate is `"error"` |
| `@allow_unsafe("reason")` | 3 | Allows `extern` calls and raw memory |
| `@ignore_metric("rule", "reason")` | 2 | Skips one quality gate for one declaration |
| `@pack` | 3 | No padding. The field order stays. |
| `@align(16)` | 3 | Alignment in bytes |
| `@pin` | 3 | The memory never moves |
| `@memory("tree")` | 3 | Memory backend hint for one function |
| `@no_suspend` | 3 | The function never waits |
| `@checkpoint("1h")` | 3 | Saves the task on a schedule |
| `@isolate` | 2 | A fault inside becomes a `Fault` error |
| `@gpu` | 3 | Compiles the function for the GPU |
| `@stage("train")` | 3 | Places the function on a cluster stage |
| `@idempotent` | 2 | The function is safe to run twice |
| `@decorator` | 2 | Makes your own decorator |

Your own decorator takes the function as its last input and gives back a new function. It runs at compile time.

```prpl
@decorator
fn retry(times: int(1, 10), f: fn(): float or HttpError): fn(): float or HttpError {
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

- Decorators apply from the bottom up.
- A decorator that runs the function again needs `@idempotent` on that function.

## 8. Generators and pipelines

A generator gives values one at a time. Its return type starts with `yield`.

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

- `a |> f(b)` means `f(a, b)`. Read `|>` as "then".
- The generator runs only when the next step asks for a value. Here it runs 9 rounds, not a billion.
- `map`, `filter`, and `take` keep streams lazy. `collect` makes a list.
- A `for` loop used as a value also gives values with `yield`.

## 9. Packages

```text
shop/
  pkg.toml          name = "shop"
  main.prpl
  greet.prpl        same package as main.prpl
  calc/add.prpl     the package shop/calc
```

```prpl
use `shop/calc`
use `std/http`

print(calc.add(2, 3))
```

- One folder is one package. Its files see each other without imports.
- `use "shop/calc"` gives the name `calc`. Code never renames a package.
- `export` makes a name public. Other names stay private.
- A dependency's name in code is its key in `pkg.toml`. Fix name clashes there, once.

## 9b. Tests

```prpl
use `std/testing`

test `double {c.n} is {c.want}` for c in [{ n: 1, want: 2 }, { n: 5, want: 10 }] {
    assert(double(c.n) == c.want)
}

test `a factory sets some fields` {
    let tea: Item = { ...any(), name: `Tea`, count: 2 }
    assert(cart_total([tea]) == tea.cents * 2)
}

test `the receipt` {
    testing.mock(`https://prices.test/usd`, `1.10`)
    testing.snapshot(receipt(demo_cart()))
}

@integration
test `files` {
    let dir = testing.tempdir()
    write(`{dir}/a.txt`, `hi`) or exit `cannot write`
}

@e2e
test `the program` {
    let r = testing.run(`main.prpl`, { args: [`--cart`, `demo`] })
    assert(r.exit == 0)
}
```

| Form | Meaning |
|---|---|
| `test "name {c.x}" for c in cases { }` | One test per case, each with its own name and result |
| `{ ...any(), name: "Tea" }` in a typed `let` | A factory: a valid random value, with some fields set |
| `testing.snapshot(v)` | Compare with the saved form. `--update` saves a change. `--ci` fails if one is missing. |
| `testing.mock(url, body)` | A fixed answer for `http.get`, in this test only |
| `testing.tempdir()` | An empty folder, deleted after the test |
| `testing.run(path, options)` | Run a program like a user. Gives `exit`, `stdout`, `stderr`. |
| `@integration`, `@e2e` | Tiers. A unit test may not touch files, programs, or the network. |
| `// mutate: skip "reason"` | Mutation tests skip this line. The reason is required. |

`prpl test --tier e2e` runs one tier. `prpl test --coverage` and `prpl mutate` count end-to-end tests too.

## 9c. Settings in `cluster.toml`

```toml
[memory]
backend = "slab"
budget = "64MB"

[memory.packages]
geometry = "tree"

[scheduler]
mode = "pinned"
cores = 4

[telemetry]
mode = "file"
```

- The program decides. A library may only hint, with `[memory] hint` in its pkg.toml.
- Every key is checked before the program runs.

## 9d. Memory limits

```prpl
use `std/mem`

let parts = mem.limit(1_000_000, () => load_all(files))
if parts is MemoryError.Full(needed, limit) {
    print(`out of memory: {needed} more bytes, limit {limit}`)
}
```

- `mem.limit(bytes, f)` gives the value of `f`, or `MemoryError.Full(needed, limit)`. Its memory is freed at once.
- `spill = "none"` with a `budget` in `cluster.toml` is zero-storage mode. Nothing goes to disk.
- In zero-storage mode, a `cap` loop, a generator, or recursion must run inside `mem.limit`. Otherwise the error is E046.
- A value that a function returns, or that a round yields, moves to the code that receives it. It stays counted.
- A loop that gives a `let mut` from outside it a new list or record each round keeps every old value. That is warning W003.

```prpl
use `std/queue`
use `std/board`

type Reading = { minute: int, celsius: float }

let recent: Ring<Reading> = queue.ring(60)
queue.push(recent, { minute: 1, celsius: 21.5 })
let cache: Board<int> = board.open(`squares`)
board.put(cache, `four`, 16)
```

- `queue.ring(n)` keeps the last `n` values. Each slot is paid for once. Values must have a fixed size, or the error is E048.
- `queue.push`, `queue.pop`, `queue.len`, and `queue.items` work on a ring. A board keeps values of one type.
- `board.open` and `queue.ring` take their type from the `let`. Without it, the error is E047.

## 9e. Arrays and shapes

```prpl
let m: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]
let row: float[3] = [10.0, 20.0, 30.0]
let sums: float[2, 3] = m + row
let column: float[2] = m[:, 0]
let all = [...m[0, :], ...row]
```

- Math on arrays works on each element. A size-1 axis or a missing axis is stretched, as in NumPy.
- The checker knows sizes from `T[N, M]` and from list literals. Sizes that conflict are E005.
- A size known only at run time (`_`) is checked by the VM. A conflict there is fault F009.
- To join lists, use spread: `[...a, ...b]`. `a + b` adds each pair of elements.

## 10. Words with a special meaning in one place

You can still use these words as names.

| Word | Special place | Form |
|---|---|---|
| `auto` | After `cap` | `cap auto` |
| `check` | After a type | `int check(n => n > 0, "must be positive")` |
| `_` | In destructuring and limits | `let [_, b] = pair`, `int(1, _)` |

## 11. Symbols

| Symbol | Meaning | Form |
|---|---|---|
| `{ }` | A block, a record, or a value inside text | `{ x: 1 }`, `"Hi {name}"` |
| `[ ]` | A list, an index, or a fixed size | `[1, 2]`, `xs[0]`, `u64[4]` |
| `( )` | A call, a group, or limits | `f(x)`, `(a + b)`, `int(0, 150)` |
| `:` | A type, or a slice | `age: int`, `a[1:5]` |
| `?` | An optional field, parameter, or type | `bio?: text`, `text?` |
| `=` | Give a value or a default | `x = 1`, `port: int = 8080` |
| `+=` `-=` `*=` `/=` | Change a `mut` value | `count += 1` |
| `+` `-` `*` `/` `%` `^` | Math. `^` is power. | `r ^ 2` |
| `==` `!=` `<` `<=` `>` `>=` | Compare | `a <= b` |
| `&&` `\|\|` `!` | And, or, not, for true and false values | `a && !b` |
| `=>` | A short function | `x => x * 2` |
| `\|>` | Pipeline: then | `xs \|> filter(f)` |
| `..` | A range. The end is left out. | `0..10` |
| `...` | Spread or rest | `{ ...user }`, `...values: float[]` |
| `\|` | A union type | `int \| text` |
| `&` | An intersection type | `Named & Aged` |
| `< >` | Type parameters or units | `Page<T>`, `float<m/s>`, `9.81<m/s^2>` |
| `@` | A decorator | `@pack` |
| `.` | A field or a package name | `user.name`, `http.get` |
| `//` | A comment | `// note` |
| Backticks | Text on one or more lines | `` `hello` `` |
| `? :` | Choose one expression | `ok ? 1 : 0` |

## 12. Removed from Draft 5

| Removed | Why | Use instead |
|---|---|---|
| `var` | `let` is the only way to declare | `let mut` |
| `match` | `if` is the only way to choose, as in your v0.1 | `if x is Shape.Circle(r)` |
| `trait` | Generic code checks at compile time that the functions exist | `fn total<T>(items: T[])` |
| `break` | Same job as `stop` | `stop` |
| `continue` | Same job as `skip` | `skip` |
| `while` | `for` is the only loop | `for count < 10 { }` |
| `parallel` | Your v0.1 word was `cap` | `cap 8`, `cap auto` |
| `region` | Every block already frees its memory when it ends | Nothing to write |
| `or stop "message"` | `stop` now leaves the loop | `or exit "message"` |
| `use "x" as y` | Package names come from `pkg.toml` only | Rename the key in `pkg.toml` |

## 13. Every form in one file

This file uses every form of the language. It parses with the grammar.

```prpl
// 1. Packages
use `std/http`
use `app/models`

export fn version(): text {
    return `1.0`
}

// 2. Types
type Point = { x: float, y: float }

type Person = {
    name: text(1, 50, `Name must have 1 to 50 letters`)
    age: int(0, 150)
    bio?: text
    city: text = `unknown`
}

type Even = int check(n => n % 2 == 0, `must be even`)
type Id = int | text
type Member = Named & Aged
type Page<T> = { items: T[], next?: text }
type Grid = float[3, 3]
type Speed = float<m/s>

enum Shape {
    Circle(float)
    Rect(float, float)
}

// 3. Values
let name = `Ada`
let mut count = 0
count += 1
let note: text? = null
let done = false
let g = 9.81<m/s^2>
let big = 1_000_000
let mask = 0xFF
let area = 3.14159 * 2.0 ^ 2
let both = count > 0 && !done || false
let rank = both ? 1 : done ? 2 : 3
let score = both ? done ? 1 : 2 : 3
let story = `
Line one
Line two
`

// 4. Destructuring and spread
let user = { name: `Ada`, age: 36 }
let { age } = user
let { name: who, ...rest } = user
let [first, ...others] = [1, 2, 3]
let older = { ...user, age: user.age + 1 }
let more = [...others, 4]

// 5. Functions
fn add(a: int, b: int): int {
    return a + b
}

fn greet(who: text, title?: text): text {
    let t = title or `friend`
    return `Hello, {t} {who}`
}

fn sum_all(...values: float[]): float {
    return sum(values)
}

fn sort_in_place(mut xs: int[]) {
    xs = sort(xs)
}

fn total_area<T>(items: T[]): float {
    return items |> map(x => area(x)) |> sum()
}

let double = (n: int) => n * 2

// 6. Errors
enum LoadError {
    NotFound(text)
    BadData(text)
}

fn load(path: text): Person or LoadError {
    let raw = read(path) or return LoadError.NotFound(path)
    let p = raw as Person or return LoadError.BadData(path)
    return p
}

let port = env(`PORT`) as int(1, 65535) or 8080
let people = read(`people.csv`) as Person[] or exit `Cannot read people.csv`

let loaded = load(`ada.json`)
if loaded is LoadError.NotFound(path) {
    exit `Missing {path}`
}
if loaded is LoadError.BadData(path) {
    exit `Bad data in {path}`
}
print(`Hello {loaded.name}`)

// 7. Choices
if count > 5 {
    print(`big`)
} else if count > 0 {
    print(`small`)
} else {
    print(`zero`)
}

fn shape_area(s: Shape): float {
    if s is Shape.Circle(r) {
        return 3.14159 * r ^ 2
    }
    if s is Shape.Rect(w, h) {
        return w * h
    }
}

// 8. The only loop
for i in 0..10 {
    print(`{i}`)
}
for p in people {
    if p.age < 18 {
        skip
    }
    print(p.name)
}
for file in files cap 8 {
    let rows = read(file) as Person[] or skip
    print(`{file}: {len(rows)}`)
}
for count < 10 {
    count += 1
}
for {
    let line = read_line() or stop
    if line == `quit` {
        stop
    }
}

// 9. Loop values, generators, pipelines
let ages = for p in people cap auto {
    yield p.age
}

fn count_up(limit: int): yield int {
    let mut i = 0
    for i < limit {
        yield i
        i += 1
    }
}

let evens = count_up(100)
    |> filter(n => n % 2 == 0)
    |> take(10)
    |> collect()

// 10. Arrays
let grid: float[2, 2] = [[1.0, 2.0], [3.0, 4.0]]
let row = grid[0, :]

// 11. Cleanup and checks
fn copy_file(from: text, to: text): void or IoError {
    assert(len(from) > 0, `from must not be empty`)
    let src = open(from) or return
    defer close(src)
    let dst = create(to) or return
    defer close(dst)
    src |> write_to(dst) or return
    return
}

// 12. Decorators
@allow_mutation(`a running total is clearer here`)
fn total(xs: float[]): float {
    let mut acc = 0.0
    for v in xs {
        acc += v
    }
    return acc
}

// 13. Tests and proofs
test `add works` {
    assert(add(2, 3) == 5, `2 + 3 is 5`)
}

prove `add is commutative` {
    let a: int(0, 1_000) = any()
    let b: int(0, 1_000) = any()
    assert(add(a, b) == add(b, a))
}

// 14. Level 3
@pack
type Header = { tag: u8, size: u32 }

@allow_unsafe(`call external checksum`)
extern fn checksum(seed: u32, data: u8[], size: usize): u32

fn checksum_of(n: usize): u32 {
    @pin
    let buf = fill(n, 0)
    return checksum(0, buf, n)
}

// The counter measures allocations. Use fill to create a list.
let before = alloc_bytes()
let items = range(1, 4)
print(alloc_bytes() > before)
print(len(items))

@gpu
fn saxpy(i: u32, a: f32, x: f32[], mut y: f32[]) {
    y[i] = a * x[i] + y[i]
}

@stage(`train`)
fn train_step(batch: Batch): Weights or TrainError {
    return update(batch)
}
```
