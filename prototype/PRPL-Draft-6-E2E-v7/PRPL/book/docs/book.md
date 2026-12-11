# PRPL by Example

## Start here

### Say hello

A program is a list of lines. PRPL runs them from top to bottom.
`print` shows text on the screen.

```prpl
test "say hello" {
    print("Hello, world")
}
```

Output:

```console
Hello, world
```

### Give a value a name

`let` gives a value a name. Put the name in braces to use it inside text.
A name made with `let` never changes.

```prpl
test "give a value a name" {
    let name = "Ana"
    let age = 31
    print("{name} is {age} years old")
    assert(age == 31)
}
```

Output:

```console
Ana is 31 years old
```

### Change a value

Add `mut` when a value must change. `+=` adds to the value.
Without `mut`, the change is an error.

```prpl
test "change a value" {
    let mut count = 0
    count += 1
    count += 1
    print("count is {count}")
    assert(count == 2)
}
```

Output:

```console
count is 2
```

## Values

### Whole numbers and decimals

An `int` is a whole number. A `float` has a decimal point.
Use `div` to divide whole numbers. `/` is for decimals only.

```prpl
test "whole numbers and decimals" {
    let apples = 7
    let people = 2
    print(div(apples, people))
    print(apples % people)
    print(7.0 / 2.0)
    print(2.0 ^ 3)
    assert(div(apples, people) == 3)
}
```

Output:

```console
3
1
3.5
8.0
```

### Lists

A list holds values in order. The first value has index 0.
`len` counts the values. A slice like `[1:3]` takes a part.

```prpl
test "lists" {
    let colors = ["red", "green", "blue", "gray"]
    print(len(colors))
    print(colors[0])
    print(colors[1:3])
    assert(colors[3] == "gray")
}
```

Output:

```console
4
red
["green", "blue"]
```

### Records

A record groups named values. Use a dot to read one value.
Braces on the left side take values out by name.

```prpl
test "records" {
    let ana = { name: "Ana", age: 31 }
    print(ana.name)
    let { name, age } = ana
    print("{name}, {age}")
    assert(age == 31)
}
```

Output:

```console
Ana
Ana, 31
```

### Copy with changes

Three dots copy every value into a new record or list.
Then you can change some values. The old record stays the same.

```prpl
test "copy with changes" {
    let ana = { name: "Ana", age: 31 }
    let older = { ...ana, age: ana.age + 1 }
    let more = [...[1, 2], 3]
    print(older)
    print(ana)
    print(more)
    assert(ana.age == 31)
}
```

Output:

```console
{ name: "Ana", age: 32 }
{ name: "Ana", age: 31 }
[1, 2, 3]
```

## Choices

### Choose with if

`if` runs a block only when the test is true.
`else if` and `else` give other paths. Only one path runs.

```prpl
test "choose with if" {
    for temp in [5, 18, 30] {
        if temp > 25 {
            print("{temp}: hot")
        } else if temp > 15 {
            print("{temp}: warm")
        } else {
            print("{temp}: cold")
        }
    }
}
```

Output:

```console
5: cold
18: warm
30: hot
```

### Ask what a value is

An `enum` lists the kinds a value can be. `is` asks which kind it is.
`is` also takes out the values inside.

```prpl
test "ask what a value is" {
    let d = Discount.Percent(10)
    if d is Discount.Percent(p) {
        print("{p} percent off")
    }
    assert(apply(1_000, d) == 900)
}
```

Output:

```console
10 percent off
```

## Loops

### Do something for each value

`for` is the only loop. This form runs once for each value in a list.

```prpl
test "do something for each value" {
    for fruit in ["apple", "pear"] {
        print("I like {fruit}")
    }
}
```

Output:

```console
I like apple
I like pear
```

### Count

`0..3` means 0, 1, and 2. The last number is not part of it.

```prpl
test "count" {
    let mut total = 0
    for i in 0..3 {
        print(i)
        total += i
    }
    assert(total == 3)
}
```

Output:

```console
0
1
2
```

### Repeat while a test is true

Put a test after `for` to repeat while it is true.
Plain `for` with no test repeats until `stop`.

```prpl
test "repeat while a test is true" {
    let mut n = 1
    for n < 100 {
        n = n * 3
    }
    print(n)
    assert(n == 243)
}
```

Output:

```console
243
```

### Skip a value or stop the loop

`skip` goes to the next value. `stop` ends the loop.

```prpl
test "skip a value or stop the loop" {
    for n in 1..10 {
        if n % 2 == 0 {
            skip
        }
        if n > 6 {
            stop
        }
        print(n)
    }
}
```

Output:

```console
1
3
5
```

### Make a list with a loop

A loop can give a list. Each `yield` adds one value to it.

```prpl
test "make a list with a loop" {
    let squares = for n in 1..5 {
        yield n * n
    }
    print(squares)
    assert(len(squares) == 4)
}
```

Output:

```console
[1, 4, 9, 16]
```

## When things fail

### Use a backup value

`as` turns text into a number. It can fail.
`or` gives the value to use when it fails.

```prpl
test "use a backup value" {
    let good = "42" as int or 0
    let bad = "forty" as int or 0
    print(good)
    print(bad)
    assert(bad == 0)
}
```

Output:

```console
42
0
```

### Say what went wrong

A function can return a value or an error. Write the two types with `or` between them.
The caller uses `is` to see which one came back.

```prpl
test "say what went wrong" {
    for word in ["7", "seven", "-3"] {
        let r = parse_count(word)
        if r is CountError.NotANumber(w) {
            print("{w} is not a number")
        } else if r is CountError.BelowZero(n) {
            print("{n} is below zero")
        } else {
            print("count is {r}")
        }
    }
}
```

```prpl
enum CountError {
    NotANumber(text)
    BelowZero(int)
}

fn parse_count(word: text): int or CountError {
    let n = word as int or return CountError.NotANumber(word)
    if n < 0 {
        return CountError.BelowZero(n)
    }
    return n
}
```

Output:

```console
count is 7
seven is not a number
-3 is below zero
```

### Limits on values

A type can set limits, like `int(0, 150)`. Data that breaks a limit gives an error.
The error message is yours.

```prpl
test "limits on values" {
    let ok = "\{\"name\": \"Tea\", \"cents\": 250, \"count\": 2}" as Item or exit "bad"
    print(money(line_total(ok)))
    let bad = "\{\"name\": \"\", \"cents\": 250, \"count\": 2}" as Item
    if bad is ValidationError {
        print(bad.message)
    }
}
```

Output:

```console
5.00
A name has 1 to 40 letters
```

## Functions

### Make a function

`fn` makes a function. Give each input a type. The type after `:` is the result.

```prpl
test "make a function" {
    print(area(3, 4))
    assert(area(2, 5) == 10)
}
```

```prpl
fn area(width: int, height: int): int {
    return width * height
}
```

Output:

```console
12
```

### Small functions and pipes

`x => x * 2` is a small function with no name.
`|>` passes a value to the next step. Read it as "then".

```prpl
test "small functions and pipes" {
    let big = [3, 8, 1, 9]
        |> filter(n => n > 2)
        |> map(n => n * 10)
        |> collect()
    print(big)
    assert(len(big) == 3)
}
```

Output:

```console
[30, 80, 90]
```

### Values on demand

A function with `yield` makes values one at a time.
`take` asks for only as many as it needs. So the list can be endless.

```prpl
test "values on demand" {
    let first = naturals() |> take(4) |> collect()
    print(first)
}
```

```prpl
fn naturals(): yield int {
    let mut n = 0
    for {
        yield n
        n += 1
    }
}
```

Output:

```console
[0, 1, 2, 3]
```

### Wrap a function

A decorator wraps a function in another function.
Mark it with `@decorator`. Then put `@name` above any function.

```prpl
test "wrap a function" {
    print(five())
    assert(five() == 10)
}
```

```prpl
@decorator
fn twice(f: fn(): int): fn(): int {
    return () => f() + f()
}

@twice
@idempotent
fn five(): int {
    return 5
}
```

Output:

```console
10
```

## A small shop, tested

### Build test data with a factory

A factory makes valid test data. `{ ...any(), name: "Tea" }` makes a random valid Item, then sets the name.
The test fixes only the fields it checks. It runs 100 times with other random values.

```prpl
test "build test data with a factory" {
    let tea: Item = { ...any(), name: "Tea", cents: 250, count: 2 }
    let cake: Item = { ...any(), cents: 400, count: 1 }
    assert(cart_total([tea, cake]) == 900)
}
```

### One recipe, many cases

`test "..." for c in cases` runs the body once per case. Each case is its own test, with its own name.
One failing case does not hide the others. The name of each case comes from its fields.

```prpl
test "apply {c.label}" for c in discount_cases() {
    let got = apply(c.total, c.discount)
    print("{money(c.total)} with {c.label} is {money(got)}")
    assert(got == c.want)
}
```

Output:

```console
── apply nothing
10.00 with nothing is 10.00
── apply 25 percent
10.00 with 25 percent is 7.50
── apply 3.00 off
10.00 with 3.00 off is 7.00
── apply 10.00 off
10.00 with 10.00 off is 0.00
── apply 5.00 off a small total
2.00 with 5.00 off a small total is 0.00
── apply 0 percent
2.05 with 0 percent is 2.05
```

### A rule that holds for every value

`any()` picks random values inside the limits. The test runs 100 times.
Here the rule is: a discount never gives a total below zero.

```prpl
test "a rule that holds for every value" {
    let total: int(0, 100_000) = any()
    let off: int(0, 200_000) = any()
    let pct: int(0, 100) = any()
    assert(apply(total, Discount.Off(off)) >= 0)
    assert(apply(total, Discount.Percent(pct)) >= 0)
    assert(apply(total, Discount.Percent(pct)) <= total)
}
```

### Show money as text

`money` writes cents as a price with two digits after the point.
The cases 10 and 123456 were added after `prpl mutate` found gaps.

```prpl
test "money({c.cents}) is {c.want}" for c in money_cases() {
    assert(money(c.cents) == c.want)
}
```

Output:

```console
── money(5) is 0.05
── money(10) is 0.10
── money(50) is 0.50
── money(1234) is 12.34
── money(123456) is 1234.56
```

### Check a whole text with a snapshot

`testing.snapshot(value)` saves the value the first time. Later runs compare it and show a diff.
`prpl test --update` saves a new snapshot when a change is right. `--ci` fails when one is missing.

```prpl
test "the receipt layout" {
    let text = receipt(demo_cart(), Discount.Percent(10))
    print(text)
    testing.snapshot(text)
}
```

Output:

```console
Tea x2 5.00
Cake x1 4.00
total 8.10
```

### Replace the network with a mock

`testing.mock(url, body)` gives a fixed answer to `http.get` in this test only.
So this stays a unit test. A unit test that reaches the real network fails.

```prpl
test "convert to dollars with a price feed" {
    testing.mock("https://prices.test/usd", "1.10")
    let usd = in_usd(1_000, "https://prices.test/usd") or exit "no exchange rate"
    print(usd)
    assert(usd == 1_100)
    testing.mock_down("https://prices.test/down")
    let failed = in_usd(1_000, "https://prices.test/down")
    assert(failed is ShopError)
}
```

Output:

```console
1100
```

### An integration test with real files

`@integration` marks a test that uses real files or services. `testing.tempdir()` gives a new empty folder.
The folder is deleted when the test ends.

```prpl
@integration
test "load a cart from a file" {
    let dir = testing.tempdir()
    write("{dir}/cart.json", "[\{\"name\": \"Tea\", \"cents\": 250, \"count\": 2}]") or exit "cannot write"
    let cart = load_cart("{dir}/cart.json") or exit "cannot load"
    print(money(cart_total(cart)))
    assert(len(cart) == 1)
    let missing = load_cart("{dir}/nothing.json")
    assert(missing is ShopError)
}
```

Output:

```console
5.00
```

### An end-to-end test runs the program

`@e2e` marks a test that runs the whole program, as a user does. `testing.run` gives the exit code and the output.

```prpl
@e2e
test "the program prints a receipt" {
    let r = testing.run("main.prpl", { args: ["--cart", "demo"] })
    assert(r.exit == 0)
    testing.snapshot(r.stdout)
    let wrong = testing.run("main.prpl", { args: ["--oops"] })
    assert(wrong.exit == 1)
    let extra = testing.run("main.prpl", { args: ["--cart", "demo", "more"] })
    assert(extra.exit == 1, "prpl mutate found that no test gave an extra argument")
}
```

## Work at the same time

### Run rounds at the same time

`cap 3` lets up to three rounds of the loop run at once.
The list keeps the order of the rounds, even when some finish early.

```prpl
test "run rounds at the same time" {
    let squares = for i in 0..6 cap 3 {
        sleep(60 - i * 10)
        yield i * i
    }
    print(squares)
    assert(squares == [0, 1, 4, 9, 16, 25])
}
```

Output:

```console
[0, 1, 4, 9, 16, 25]
```

### Give a task a memory limit

`mem.limit(bytes, f)` runs `f` inside a memory boundary. It gives the value of `f`, or `MemoryError.Full`.
When memory runs out, the boundary frees its memory at once. Then the program goes on.
In zero-storage mode, every loop with `cap` must run inside such a boundary.

```prpl
test "give a task a memory limit" {
    let fits = mem.limit(10_000, () => len(numbers(10))) or -1
    print(fits)
    let too_big = mem.limit(1_000, () => len(numbers(500)))
    if too_big is MemoryError.Full(needed, limit) {
        print("needed {needed} more bytes, but the limit is {limit}")
    }
    assert(fits == 10)
}
```

```prpl
fn numbers(n: int): int[] {
    let xs = for i in 0..n {
        yield i
    }
    return xs
}
```

Output:

```console
10
needed 4016 more bytes, but the limit is 1000
```

### Keep the last values in a ring

A ring queue has a fixed number of slots. When it is full, a new value takes the place of the oldest one.
Each slot is paid for once. A loop that pushes a million values uses the same memory as one that pushes three.
A ring holds values of one fixed size: numbers, bool, or records of them.

```prpl
test "keep the last values in a ring" {
    let recent: Ring<Reading> = queue.ring(3)
    for i in 0..10 {
        queue.push(recent, { minute: i, celsius: 20.0 + float(i) })
    }
    let last = queue.items(recent) |> map(r => r.minute) |> collect()
    print(last)
    assert(last == [7, 8, 9])
    let fits = mem.limit(2_000, () => count_in_ring(100_000)) or -1
    print(fits)
    assert(fits == 3)
}
```

```prpl
type Reading = { minute: int, celsius: float }

fn count_in_ring(n: int): int {
    let r: Ring<Reading> = queue.ring(3)
    for i in 0..n {
        queue.push(r, { minute: i, celsius: 0.0 })
    }
    return queue.len(r)
}
```

Output:

```console
[7, 8, 9]
3
```

## Tests that write the book

### How this book is made

Each page of this book is a test. `@doc` gives the page its place.
The `///` lines above the test become the text of the page.
`prpl doc` runs every test first. If one fails, it writes no pages.
So the code and output on every page are real.

```prpl
test "how this book is made" {
    let pages_need_passing_tests = true
    print(pages_need_passing_tests)
    assert(pages_need_passing_tests)
}
```

Output:

```console
true
```
