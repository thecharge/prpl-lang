# Chapter 3: Unified Backtick Strings
PRPL uses one string literal form: backticks (`` `...` ``).
Backtick strings span one or many lines and interpolate `{expr}` directly.
Check character length with `.len` and UTF-8 byte size with `.byte_len`.
> **Why PRPL does this:** One multiline backtick form eliminates nested quote escaping in JSON, HTML, and shell text.
## Common Errors
Double quotes (`"`) and single quotes (`'`) fail with `E001`.
Escape a literal opening brace as `\{` so the parser does not interpolate it.
## Step-by-Step: Log Sanitizer and URL Slug Builder
1. Trim, lowercase, and replace spaces using `std/text`.
2. Encode query parameters safely with `text.url_encode`.
3. Split fixed-size chunks with `.chunks(n)` and iterate characters with `for ch in s`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvdGV4dGAKbGV0IHNsdWcgPSB0ZXh0LnJlcGxhY2UodGV4dC5sb3dlcih0ZXh0LnRyaW0oYCAgUFJQTCBUb3VyICBgKSksIGAgYCwgYC1gKQphc3NlcnQoc2x1ZyA9PSBgcHJwbC10b3VyYCkKcHJpbnQoc2x1ZykK&level=1).
## Exercise
Write a slug helper that trims `  PRPL Tour  ` and asserts `prpl-tour`.
<details><summary>Show solution</summary> `let slug = sanitize_slug(`  PRPL Tour  `); assert(slug == `prpl-tour`)`</details>

```prpl
use `std/text`

fn sanitize_slug(raw: text): text { return text.replace(text.lower(text.trim(raw)), ` `, `-`) }

test `Unified Backtick Strings and Templating` {
    let lang = `PRPL`
    let path = `C:\\users\\ada\\\{literal}`
    let raw_title = `  PRPL Systems Tour  `
    let slug = sanitize_slug(raw_title)
    let query = text.url_encode(`a b&c`)
    let banner = `Welcome to "{lang}" v1.0
Single 'quotes' and "double" quotes need zero escaping.
Slug: {slug}`
    let mut upper_chars = 0
    for ch in lang {
        if ch == ch.upper() { upper_chars += 1 }
    }
    let chunks = `abcdef`.chunks(2)
    assert(path.contains(`\{literal}`), `escaped braces stay literal`)
    assert(slug == `prpl-systems-tour`, `slug trims and lowers spaces`)
    assert(query == `a%20b%26c`, `url_encode escapes spaces and ampersands`)
    assert(lang.len == 4 && lang.byte_len == 4, `ASCII len matches byte_len`)
    assert(upper_chars == 4 && chunks == [`ab`, `cd`, `ef`], `iterable and chunkable text`)
    assert(banner.lines.len == 3, `multiline backtick text`)
    print(`slug={slug} query={query} chunks={chunks}`)
}
```

Output:

```text
slug=prpl-systems-tour query=a%20b%26c chunks=["ab", "cd", "ef"]
```

Verified test: `Unified Backtick Strings and Templating` (`b627cc4c41b3`).
