# Chapter 3: Unified Backtick Strings
PRPL has one string literal form: backticks (`` `...` ``).
Backtick strings span one line or many lines and support `{expr}` templating.
Double quotes (`"`) and single quotes (`'`) are rejected with `E001`.

## Step-by-Step: Writing and Templating Strings
1. Wrap any single-line or multiline text in backticks.
2. Insert values with `{expr}`. Escape a literal brace as `\{` or backtick as `` \` ``.
3. Iterate characters with `for ch in text` or split fixed blocks with `.chunks(n)`.

```prpl
test `Unified Backtick Strings and Templating` {
    let lang = `PRPL`
    let path = `C:\\users\\ada\\\{literal}`
    let banner = `Welcome to "{lang}" v1.0
Single 'quotes' and "double" quotes need zero escaping.
Path: {path}`

    let mut upper_chars = 0
    for ch in lang {
        if ch == ch.upper() {
            upper_chars += 1
        }
    }
    let chunks = `abcdef`.chunks(2)
    assert(path.contains(`\{literal}`), `escaped braces stay literal`)
    assert(upper_chars == 4 && chunks == [`ab`, `cd`, `ef`], `iterable and chunkable text`)
    assert(banner.lines.len == 3, `multiline backtick text`)
    print(`path={path} chunks={chunks}`)
}
```

Output:

```text
path=C:\users\ada\{literal} chunks=["ab", "cd", "ef"]
```

Verified test: `Unified Backtick Strings and Templating` (`0d6ce7322c2c`).
