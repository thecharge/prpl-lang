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

Build a standalone executable on Linux. Install Zig and put it on your PATH for native builds.

```bash
prpl build hello/main.prpl -o greet
```

```bash
./greet
```

```text
Hello, PRPL!
```

In `hello/main.prpl`, change the name in the call to ``greet(`Ada`)``. Run the VM command again.
You should see `Hello, Ada!`. Rebuild to change the executable too.

If you write `greet("Ada")`, the compiler reports `E001` on that line.
Replace both quotes with backticks. Use backticks for multiline text too.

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
