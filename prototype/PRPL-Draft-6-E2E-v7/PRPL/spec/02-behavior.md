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

**S-FN-5** Functions MAY share a name when their first parameters have different types. The call picks the function by the first argument type.

**S-FN-6** `fn(T): R` is a function type. `fn(T): R or E` is a function type that can fail.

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

**S-DEC-6** Decorators apply from the bottom up. The decorator nearest the declaration applies first.

**S-DEC-7** `@retry` and other user decorators that call the function again MUST require `@idempotent`. Otherwise error E021.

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
    let res = http.get("https://shop.example/price/{id}") or return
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

**S-ERR-8** (R-ERR-5) A fault MUST stop the current task. It MUST run that task's `defer` lines and free its region. The parent then gets the fault.

**S-ERR-9** (R-ERR-5) At the top, a fault MUST print its code and message and end the program with code 2.

**S-ERR-10** `@isolate` on a function MUST turn a fault inside it into the error value `Fault`.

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

