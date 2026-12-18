# Chapter 1: Hello World, Install, and First Program
Run a PRPL program in the VM or compile it to a native executable.
The book shows each lesson test and its recorded output.

## Create your first project
Install PRPL using the Linux instructions in the packaging guide.
Open a terminal in a writable directory. Run `prpl --version` to check your installation.
Choose a directory without an existing `hello` folder.
```bash
prpl init hello
prpl run --vm hello/main.prpl
prpl test --vm hello/main_test.prpl
```

## How the Toolchain Works
```mermaid
flowchart LR
    Src["PRPL Source (.prpl)"] --> Check["prpl check / fmt"]
    Check --> VM["prpl run --vm (Tier-0 VM)"]
    Check --> Build["prpl build (Native C11 / WASM / GPU)"]
    Check --> Test["prpl test / mutate / prove / doc"]
    Check --> IDE["Browser WASM IDE"]
```

## Your First 15-Minute Program
Write a typed function with `fn`, loop with `for i in 1..6`, and print results clearly.
Use the browser editor to try the starter project without installing PRPL.

```prpl
fn square(n: int): int {
    return n * n
}

test "Hello World and First Function" {
    let mut total = 0
    for i in 1..6 {
        total += square(i)
    }
    assert(total == 55, "sum of squares 1..5 is 55")
    print("Hello, PRPL! sum_of_squares = {total}")
}
```

Output:

```text
Hello, PRPL! sum_of_squares = 55
```

Verified test: `Hello World and First Function` (`5ba7042a0656`).
