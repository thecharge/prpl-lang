# Tiny Book

## Basics

### Double a number

`double` gives two times its input.

```prpl
test `double a number` {
    print(double(sample()))
    assert(double(4) == 8)
}
```

```prpl
fn sample(): int {
    return 21
}
```

Output:

```console
42
```
