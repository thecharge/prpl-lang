# Chapter 3: Raw Strings, Multiline Text, and Streamable Text
PRPL gives you three clean string literals with zero ambiguity.

| Literal | Interpolation `{expr}` | Backslash Escapes `\` | Multiline |
| :--- | :--- | :--- | :--- |
| `"hello {name}"` | Yes | Yes | No |
| `"""..."""` | Yes | Yes | Yes |
| `` `C:\raw\{literal}` `` | No | No | Yes |

## Pure Raw Backtick Strings
Backtick strings never interpret `{expr}` or `\`, making regexes, Windows paths, and JSON templates effortless.

## Iterable and Streamable `text`
Every `text` value works directly in `for ch in s` loops, pipelines (`s |> ...`), `.chars()`, `.lines()`, and `.chunks(n)`.

```prpl
test "Raw Backticks, Multiline Text, and Streamable Text" {
    let lang = "PRPL"
    let raw_path = `C:\users\ada\{literal}`
    let banner = """Welcome to "{lang}" v1.0
Single 'quotes' and "double" quotes work cleanly.
Raw path: {raw_path}"""

    let mut upper_chars = 0
    for ch in lang {
        if ch == ch.upper() {
            upper_chars += 1
        }
    }
    let chunks = "abcdef".chunks(2)
    assert(raw_path.contains(`{literal}`), "backticks stay 100% raw")
    assert(upper_chars == 4 && chunks == ["ab", "cd", "ef"], "iterable and chunkable text")
    assert(banner.lines.len == 3, "multiline triple-quoted text")
    print("raw={raw_path} chunks={chunks}")
}
```

Output:

```text
raw=C:\users\ada\{literal} chunks=["ab", "cd", "ef"]
```

Verified test: `Raw Backticks, Multiline Text, and Streamable Text` (`063e007964f5`).
