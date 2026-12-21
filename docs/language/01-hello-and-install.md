# Chapter 1: Install and Hello World
Install PRPL with one command, create a project, and run it.

## Install PRPL
Download the prebuilt Linux or macOS binary (SHA-256 verified):
```bash
curl -fsSL https://github.com/thecharge/prpl-lang/releases/latest/download/install.sh | sh
prpl --version
```

## Create and Run Your First Program
Create a new project folder and run it directly:
```bash
prpl init hello
prpl run hello/main.prpl
prpl test hello/main_test.prpl
```

## Your First Function and Test
Every PRPL file can include runnable `test` blocks right next to your code.
No extra test runner or config file is needed.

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
