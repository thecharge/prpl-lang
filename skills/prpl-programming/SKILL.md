---
name: prpl-programming
description: Create a PRPL package, run it on the Tier-0 VM, and test its shared greeting function.
---

# Start a PRPL package

Use the installed PRPL compiler. Choose an empty workspace to avoid overwriting existing files.
Keep shared functions in the package so the program and its tests use the same implementation.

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
    return "Hello, {name}!"
}
```

The unit test in `main_test.prpl` checks the greeting.

```prpl
@unit
test "greet returns greeting" {
    assert(greet("PRPL") == "Hello, PRPL!", "greets caller")
}
```

After editing the greeting, update the expected result and rerun the test.
Check the program output separately because the unit test checks only the function.
