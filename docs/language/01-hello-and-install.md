# Chapter 1: Install and Hello World
Install PRPL with one command, scaffold a project, and run verified tests.
```bash
bash install.sh && export PATH="$HOME/.local/bin:$PATH" && prpl --version
prpl init hello && prpl run --vm hello/main.prpl && prpl test --vm hello/main_test.prpl
```
> **Why PRPL does this:** One string form and built-in tests remove syntax ambiguity for humans and AI agents.
## Common Errors
Double or single quotes fail with `E001`. Use backticks (`` `Ada` ``) for all text literals.
Start an interactive session with `prpl repl`.
See the [Standard Library Index](../std/index.md), [Design System and TUI Guide](../guides/design-system-and-tui.md), or [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=Zm4gY3ViZShuOiBpbnQpOiBpbnQgeyByZXR1cm4gbiAqIG4gKiBuIH0KbGV0IG11dCBzdW0gPSAwCmZvciBpIGluIDEuLj00IHsgc3VtICs9IGN1YmUoaSkgfQphc3NlcnQoc3VtID09IDEwMCkKcHJpbnQoYHN1bT17c3VtfWApCg&level=1).
## Exercise
Write `fn cube(n: int): int` and assert that cubes of `1..=4` sum to `100`.
<details><summary>Show solution</summary> `fn cube(n: int): int { return n * n * n }`</details>

```prpl
use `std/text`

fn square(n: int): int { return n * n }

fn greet_banner(name: text, count: int): text { return `Hello, {name}! Processed {count} items.` }

test `Hello World and First Function` {
    let users = [`Ada`, `Linus`, `Grace`]
    let mut total_squares = 0
    for i in 1..6 {
        total_squares += square(i)
    }
    let first_user = users[0]
    let banner = greet_banner(first_user, users.len)
    let greeting = `Welcome, {first_user}!`
    assert(users.len == 3, `three users in batch`)
    assert(total_squares == 55, `sum of squares 1..=5 equals 55`)
    assert(banner == `Hello, Ada! Processed 3 items.`, `banner formats name and count`)
    assert(greeting == `Welcome, Ada!`, `backtick string interpolates binding`)
    print(`{banner} sum_of_squares={total_squares}`)
}
```

Output:

```text
Hello, Ada! Processed 3 items. sum_of_squares=55
```

Verified test: `Hello World and First Function` (`96456bb0dae8`).
