# Chapter 3: Strings and Text
PRPL has three string forms, each with one clear job:

| Form | Interpolation `{x}` | Escapes `\n` | Multiline | Best Used For |
| :--- | :--- | :--- | :--- | :--- |
| `"hi {name}"` | Yes | Yes | No | Everyday text and formatting |
| `"""..."""` | Yes | Yes | Yes | Multi-line templates and messages |
| `` `raw\text` `` | No | No | Yes | Regexes, JSON literals, file paths |

## Why Backticks Disable Interpolation
Backticks never interpret `{...}` or `\`.
That lets you write JSON (`{"ok":true}`) or regexes (`\d+`) without escaping anything.

## Formatting Cleanly
Bind complex expressions to a variable first, then interpolate the variable name (`"{label}"`).
Every `text` value also supports `for ch in s`, `.upper()`, `.lower()`, `.lines`, and `.chunks(n)`.

```prpl
test `Raw Backticks, Multiline Text, and Streamable Text` {
    let lang = `PRPL`
    let raw_path = `C:\\users\\ada\\\{literal}`
    let banner = `Welcome to "{lang}" v1.0
Single 'quotes' and "double" quotes work cleanly.
Raw path: {raw_path}`

    let mut upper_chars = 0
    for ch in lang {
        if ch == ch.upper() {
            upper_chars += 1
        }
    }
    let chunks = `abcdef`.chunks(2)
    assert(raw_path.contains(`\{literal}`), `backticks stay 100% raw`)
    assert(upper_chars == 4 && chunks == [`ab`, `cd`, `ef`], `iterable and chunkable text`)
    assert(banner.lines.len == 3, `multiline triple-quoted text`)
    print(`raw={raw_path} chunks={chunks}`)
}
```

Output:

```text
raw=C:\users\ada\{literal} chunks=["ab", "cd", "ef"]
```

Verified test: `Raw Backticks, Multiline Text, and Streamable Text` (`98f9f668cae2`).
