# Chapter 1: Hello World, Install, and First Program
PRPL is a compiled language that reads like Python and runs at native C speed.
It has no garbage collector, no hidden pauses, and one unified toolchain binary.
Every code example in this book comes from a verified, runnable test.

## Quick Install (Zero Rust, Python, or Z3 Needed)
```bash
# Install locally via the universal SHA-256 verified script
./scripts/install.sh

# Or launch a new project and run your first file
prpl init hello
prpl run examples/01_hello.prpl
prpl build examples/01_hello.prpl -o ./hello_bin && ./hello_bin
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
Click **Try in Browser IDE** above any snippet to run or edit it immediately.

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
