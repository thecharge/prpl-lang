# Chapter 1: Install and Hello World
Install PRPL with one command, create a project, and run it.

## Install PRPL
On Linux x86_64, download `install.sh` from the PRPL release page.
The installer checks the archive against the published SHA-256 digest.
```bash
bash install.sh
export PATH="$HOME/.local/bin:$PATH"
prpl --version
```

## Create and Run Your First Program
Create a new project folder and run it directly:
```bash
prpl init hello
prpl run hello/main.prpl
prpl test hello/main_test.prpl
```

## Step-by-Step: Your First Function and Test
1. Define a typed function with `fn name(arg: type): return_type`.
2. Call it inside a `test` block and check the result with `assert(...)`.
3. Run `prpl test main.prpl` to verify both code and output.

```prpl
fn square(n: int): int {
    return n * n
}

test `Hello World and First Function` {
    let mut total = 0
    for i in 1..6 {
        total += square(i)
    }
    assert(total == 55, `sum of squares 1..5 is 55`)
    print(`Hello, PRPL! sum_of_squares = {total}`)
}
```

Output:

```text
Hello, PRPL! sum_of_squares = 55
```

Verified test: `Hello World and First Function` (`1cbd0630a312`).
