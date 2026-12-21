Create a project in an empty directory.

```bash
prpl init hello
```

Run the new program.

```bash
prpl run --vm hello/main.prpl
```

```text
Hello, PRPL!
```

Test the greeting.

```bash
prpl test --vm hello/main_test.prpl
```

```text
PASS greet returns greeting
```

The following source files come from the compiler built from this checkout.
The program and its test call the same function in `greeting.prpl`.

```prpl
fn greet(name: text): text {
    return `Hello, {name}!`
}
```

The unit test in `main_test.prpl` checks the greeting.

```prpl
@unit
test `greet returns greeting` {
    assert(greet(`PRPL`) == `Hello, PRPL!`, `greets caller`)
}
```
