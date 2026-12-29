# Chapter 1: Install and Hello World
Install PRPL with one command, scaffold a project, and run verified tests.
## Install PRPL
Download `install.sh` on Linux or macOS, or use PowerShell on Windows.
The installer verifies the archive SHA-256 digest before unpacking.
```bash
bash install.sh
export PATH="$HOME/.local/bin:$PATH"
prpl --version
```
## Three-Command Quickstart
Create a package, run it in the VM, and execute its unit test:
```bash
prpl init hello
prpl run --vm hello/main.prpl
prpl test --vm hello/main_test.prpl
```
Start an interactive session at any time with `prpl repl`.
## Common Errors
Double quotes (`"Ada"`) and single quotes (`'Ada'`) fail with `E001`.
Replace quotes with backticks (`` `Ada` ``).
## Step-by-Step: Your First Typed App
1. Write a typed helper function with `fn name(arg: type): return_type`.
2. Compute a sum in a `for` loop and format a greeting banner.
3. Verify every result with `assert(...)` inside a `test` block.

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
    assert(total_squares == 55, `sum of squares 1..5 is 55`)
    assert(banner == `Hello, Ada! Processed 3 items.`, `greeting formats name and count`)
    print(`{banner} sum_of_squares={total_squares}`)
}
```

Output:

```text
Hello, Ada! Processed 3 items. sum_of_squares=55
```

Verified test: `Hello World and First Function` (`a95600265739`).
