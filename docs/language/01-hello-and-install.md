# Chapter 1: Install and Hello World
Install PRPL with one command, scaffold a project, and run verified tests.
```bash
bash install.sh && export PATH="$HOME/.local/bin:$PATH" && prpl --version
prpl init hello && prpl run --vm hello/main.prpl && prpl test --vm hello/main_test.prpl
```
Double or single quotes fail with `E001`; use backticks (`` `Ada` ``). Start an interactive session with `prpl repl`.
See the [Standard Library Index](../std/index.md) and [Design System & TUI Guide](../guides/design-system-and-tui.md).
## Exercise
Write `fn cube(n: int): int` and assert that cubes of `1..=4` sum to `100`.

```prpl
use `std/text`

fn square(n: int): int { return n * n }

fn greet_banner(name: text, count: int): text { return `Hello, {name}! Processed {count} items.` }

test `Hello World and First Function` {
    let users = [`Ada`, `Linus`, `Grace`]
    let mut total_squares = 0
    for i in 1..6 { total_squares += square(i) }
    let banner = greet_banner(users[0], users.len)
    assert(total_squares == 55 && banner == `Hello, Ada! Processed 3 items.`, `sum of squares and greeting`)
    print(`{banner} sum_of_squares={total_squares}`)
}
```

Output:

```text
Hello, Ada! Processed 3 items. sum_of_squares=55
```

Verified test: `Hello World and First Function` (`ef15f78df9d7`).
