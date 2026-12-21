# Built-Ins & Standard Library Reference

Use built-in functions directly. Import a module before calling its functions.

```mermaid
flowchart LR
  Source["PRPL file"] --> Call["Call a built-in function"]
  Source --> Import["Import a standard module"]
  Import --> Method["Call a module function"]
```

## Run an example

Save the example as `main.prpl`. Run these commands from its directory.

```sh
prpl check --level 3 main.prpl
prpl run --level 3 main.prpl
prpl run --vm --level 3 main.prpl
prpl run --tree-shake --optimize --level 3 main.prpl
```

For proof blocks, use `prpl prove --level 3 main.prpl` instead of the run commands.
Use a fresh directory for file examples. The comments describe each input and expected file.
A `reject` comment shows an invalid call. The checker reports E005 if you run that line alone.
An `input` comment gives the contents of `input.txt` without a final newline.
A `stdin` comment gives one line to type. An `environment` comment lists a variable to set.
A `contents` comment uses JSON escapes for the exact file contents.

## Built-in functions

### `print`

Show a value on its own line.

Signature `fn(...args: any): void`

```prpl
// reject: print(1 + true)
print(`hello`)
print(0, false)
```

The command prints the following result.

```text
hello
0 false
```

### `read`

Load a file. Handle a missing file before using the data.

Signature `fn(path: text): Data or IoError`

```prpl
// reject: read()
// input: sample
let raw = read(`input.txt`) or exit `read failed`
print(raw)
print(is_err(read(`missing.txt`)))
```

The command prints the following result.

```text
sample
true
```

### `read_line`

Read one line from standard input or an open file. The result excludes the line ending. Close files after reading.

Signature `fn(file?: File): text or IoError`

```prpl
// reject: read_line(1)
// input: archive
// stdin: sample
let line = read_line() or exit `read failed`
print(line)
print(is_err(read_line()))
let file = open(`input.txt`) or exit `cannot open input`
print(read_line(file) or exit `cannot read input`)
print(is_err(read_line(file)))
close(file)
print(is_err(read_line(file)))
```

The command prints the following result.

```text
sample
true
archive
true
true
```

### `read_lines`

Visit each line in a text file.

Signature `fn(path: text): stream<text> or IoError`

```prpl
// reject: read_lines()
// input: sample
let parts = read_lines(`input.txt`) or exit `read failed`
for part in parts {
    print(part)
}
let lines = read_lines(`input.txt`) or exit `read failed`
print(len(collect(lines)))
```

The command prints the following result.

```text
sample
1
```

### `read_chunks`

Read a file in blocks. The minimum block size is 1024 bytes.

Signature `fn(path: text, chunk_bytes: int): stream<text> or IoError`

```prpl
// reject: read_chunks()
// input: sample
let parts = read_chunks(`input.txt`, 1024) or exit `read failed`
for part in parts {
    print(part)
}
let single = read_chunks(`input.txt`, 1) or exit `read failed`
print(len(collect(single)))
```

The command prints the following result.

```text
sample
1
```

### `write`

Save text. On Unix, atomic mode replaces the file and syncs its directory before returning. Use empty text and remove to delete a file. Use atomic_lines to copy files with one added newline each.

Signature `fn(path: text, content: text | text[], mode?: text): void or IoError`

```prpl
// reject: write()
// output-file: output.txt
// contents: "sample"
write(`output.txt`, ``) or exit `write failed`
write(`output.txt`, ``, `remove`) or exit `remove failed`
write(`output.txt`, `sample`, `atomic`) or exit `write failed`
write(`output.txt`, [`output.txt`], `atomic_lines`) or exit `copy failed`
assert(text(read(`output.txt`) or exit `read failed`) == `sample\n`)
write(`output.txt`, `sample`, `atomic`) or exit `write failed`
print(`saved`)
```

The command prints the following result.

```text
saved
```

### `write_csv`

Use record fields as column names. Each record becomes one row.

Signature `fn(rows: T[] | stream<T>, path: text): void or IoError`

```prpl
// reject: write_csv()
// output-file: output.csv
// contents: "label,id\n\"red,blue\",7\n"
write_csv([{ label: ``, id: 0 }], `output.csv`) or exit `write failed`
write_csv([{ label: `red,blue`, id: 7 }], `output.csv`) or exit `write failed`
print(`saved`)
```

The command prints the following result.

```text
saved
```

### `write_psv`

Stream validated records to a pipe-separated (PSV) file.

Signature `fn(rows: T[] | stream<T>, path: text): void or IoError`

```prpl
// reject: write_psv()
// output-file: output.psv
// contents: "label|id\n\"red|blue\"|7\n"
write_psv([{ label: `red|blue`, id: 7 }], `output.psv`) or exit `write failed`
print(`saved`)
```

The command prints the following result.

```text
saved
```

### `write_tsv`

Stream validated records to a tab-separated (TSV) file.

Signature `fn(rows: T[] | stream<T>, path: text): void or IoError`

```prpl
// reject: write_tsv()
// output-file: output.tsv
// contents: "label\tid\nalpha\t7\n"
write_tsv([{ label: `alpha`, id: 7 }], `output.tsv`) or exit `write failed`
print(`saved`)
```

The command prints the following result.

```text
saved
```

### `write_json`

Stream a validated value, list, or lazy stream to a JSON file.

Signature `fn(value: T | T[] | stream<T>, path: text): void or IoError`

```prpl
// reject: write_json()
// output-file: output.json
// contents: "[{\"id\":7,\"label\":\"alpha\"}]"
write_json([{ id: 7, label: `alpha` }], `output.json`) or exit `write failed`
print(`saved`)
```

The command prints the following result.

```text
saved
```

### `write_jsonl`

Stream validated records one JSON object per line to a JSONL file.

Signature `fn(rows: T[] | stream<T>, path: text): void or IoError`

```prpl
// reject: write_jsonl()
// output-file: output.jsonl
// contents: "{\"id\":1,\"tag\":\"a\"}\n{\"id\":2,\"tag\":\"b\"}\n"
write_jsonl([{ id: 1, tag: `a` }, { id: 2, tag: `b` }], `output.jsonl`) or exit `write failed`
print(`saved`)
```

The command prints the following result.

```text
saved
```

### `open`

Open an existing file for reading. Close the handle when you finish.

Signature `fn(path: text): File or IoError`

```prpl
// reject: open()
// input: sample
let handle = open(`input.txt`) or exit `cannot access file`
close(handle)
print(`closed`)
let other = open(`input.txt`) or exit `open failed`
close(other)
```

The command prints the following result.

```text
closed
```

### `create`

Create an empty file. This operation replaces the contents of an existing file.

Signature `fn(path: text): File or IoError`

```prpl
// reject: create()
// output-file: output.txt
// contents: ""
let handle = create(`output.txt`) or exit `cannot access file`
close(handle)
print(`closed`)
let other = create(`output.txt`) or exit `create failed`
close(other)
```

The command prints the following result.

```text
closed
```

### `close`

Release an open file handle.

Signature `fn(file: File): void`

```prpl
// reject: close()
// input: sample
let handle = open(`input.txt`) or exit `cannot access file`
close(handle)
print(`closed`)
let other = open(`input.txt`) or exit `open failed`
close(other)
```

The command prints the following result.

```text
closed
```

### `abs`

Find the distance from zero.

Signature `fn(x: int | float): int | float`

```prpl
// reject: abs()
print(abs(-2))
print(abs(0))
```

The command prints the following result.

```text
2
0
```

### `dot_i8`

Multiply matching signed bytes and add their products. Both lists need the same length.

Signature `fn(a: int[], b: int[]): int`

```prpl
// reject: dot_i8([true], [1])
print(dot_i8([-128, 127, 2], [1, -1, 3]))
print(dot_i8([], []))
```

The command prints the following result.

```text
-249
0
```

### `norm2_i8`

Add the squares of signed bytes. Each value must be between -128 and 127.

Signature `fn(a: int[]): int`

```prpl
// reject: norm2_i8([true])
print(norm2_i8([-128, 127]))
print(norm2_i8([]))
```

The command prints the following result.

```text
32513
0
```

### `sqrt`

Find the positive square root of nine.

Signature `fn(x: float): float`

```prpl
// reject: sqrt()
print(sqrt(9.0))
print(sqrt(0.0))
```

The command prints the following result.

```text
3.0
0.0
```

### `round`

Round to the nearest integer. A tie goes toward positive infinity.

Signature `fn(x: float): int`

```prpl
// reject: round()
print(round(-2.5))
print(round(0.5))
```

The command prints the following result.

```text
-2
1
```

### `floor`

Find the largest integer no greater than the input.

Signature `fn(x: float): int`

```prpl
// reject: floor()
print(floor(-2.1))
print(floor(0.0))
```

The command prints the following result.

```text
-3
0
```

### `min`

Pass one list to find its smallest item. An empty list returns null.

Signature `fn(xs: T[]): T?`

```prpl
// reject: min()
print(min([7, -2, 4]))
print(min([0]))
```

The command prints the following result.

```text
-2
0
```

### `max`

Pass one list to find its largest item. An empty list returns null.

Signature `fn(xs: T[]): T?`

```prpl
// reject: max()
print(max([7, -2, 4]))
print(max([0]))
```

The command prints the following result.

```text
7
0
```

### `div`

Divide integers and discard the fractional part.

Signature `fn(a: int, b: int): int`

```prpl
// reject: div()
print(div(7, 2))
print(div(0, 1))
```

The command prints the following result.

```text
3
0
```

### `decimal`

Convert an integer, float, or numeric text into an exact base-10 decimal.

Signature `fn(x: int | float | text | decimal): decimal`

```prpl
// reject: decimal()
print(decimal(3) + 0.25d)
print(decimal(`19.99`) * 2)
```

The command prints the following result.

```text
3.25
39.98
```

### `float`

Convert an integer to a floating-point value.

Signature `fn(x: int | float): float`

```prpl
// reject: float()
print(float(3))
print(float(0))
```

The command prints the following result.

```text
3.0
0.0
```

### `int`

Convert a floating-point value to an integer by discarding the fractional part.

Signature `fn(x: float | text | bool): int`

```prpl
// reject: int()
print(int(3.2))
print(int(0.0))
```

The command prints the following result.

```text
3
0
```

### `len`

Count Unicode scalar values in text or items in a list.

Signature `fn(x: text | T[]): int`

```prpl
// reject: len()
print(len(`é`))
print(len(``))
```

The command prints the following result.

```text
1
0
```

### `byte_len`

Count bytes in UTF-8 text. Compare this example with len.

Signature `fn(s: text): int`

```prpl
// reject: byte_len()
print(byte_len(`é`))
print(byte_len(``))
```

The command prints the following result.

```text
2
0
```

### `sum`

Add all the numbers in a list.

Signature `fn(xs: int[] | float[]): int | float`

```prpl
// reject: sum()
print(sum([1, 2]))
print(sum([]))
```

The command prints the following result.

```text
3
0
```

### `mean`

Find the arithmetic mean of a nonempty list.

Signature `fn(xs: float[]): float`

```prpl
// reject: mean()
print(mean([1.0, 2.0]))
print(mean([0.0]))
```

The command prints the following result.

```text
1.5
0.0
```

### `map`

Add one to each item and return the new list.

Signature `fn(xs: T[], f: fn(T): U): U[]`

```prpl
// reject: map()
print(map([1, 2], x => x + 1))
print(map([0], x => x + 1))
```

The command prints the following result.

```text
[2, 3]
[1]
```

### `filter`

Keep only items that satisfy the condition.

Signature `fn(xs: T[], f: fn(T): bool): T[]`

```prpl
// reject: filter()
print(filter([1, 2], x => x > 1))
print(filter([0], x => x > 0))
```

The command prints the following result.

```text
[2]
[]
```

### `take`

Keep up to the requested number of items from the start.

Signature `fn(xs: T[], n: int): T[]`

```prpl
// reject: take()
print(take([1, 2], 1))
print(take([1], 0))
```

The command prints the following result.

```text
[1]
[]
```

### `collect`

Turn the values from a generator into a list.

Signature `fn(xs: yield T): T[]`

```prpl
// reject: collect()
fn numbers(): yield int {
    yield 1
    yield 2
}
print(collect(numbers()))
print(collect([1]))
```

The command prints the following result.

```text
[1, 2]
[1]
```

### `first`

Read the first item. An empty list returns null.

Signature `fn(xs: T[]): T?`

```prpl
// reject: first()
print(first([3, 5]))
print(first([0]))
```

The command prints the following result.

```text
3
0
```

### `sort`

Put the numbers in ascending order.

Signature `fn(xs: T[]): T[]`

```prpl
// reject: sort()
print(sort([10, 2, -1]))
print(sort([0]))
```

The command prints the following result.

```text
[-1, 2, 10]
[0]
```

### `upper`

Convert letters to uppercase. A letter can expand into two letters.

Signature `fn(s: text): text`

```prpl
// reject: upper()
print(upper(`Straße Abé αя`))
print(len(upper(``)))
```

The command prints the following result.

```text
STRASSE ABÉ ΑЯ
0
```

### `lower`

Convert letters to lowercase. Greek sigma changes at the end of a word.

Signature `fn(s: text): text`

```prpl
// reject: lower()
print(lower(`İ ΟΣ ΟΣΑ Б`))
print(len(lower(``)))
```

The command prints the following result.

```text
i̇ ος οσα б
0
```

### `range`

Include the start and exclude the end.

Signature `fn(start: int, end: int): int[]`

```prpl
// reject: range()
print(range(1, 3))
print(range(2, 2))
```

The command prints the following result.

```text
[1, 2]
[]
```

### `is_ok`

Check whether a value passes validation.

Signature `fn(r: T or E): bool`

```prpl
// reject: is_ok()
print(is_ok(42 as int))
print(is_ok(`bad` as int))
```

The command prints the following result.

```text
true
false
```

### `is_err`

Check whether a value fails validation.

Signature `fn(r: T or E): bool`

```prpl
// reject: is_err()
print(is_err(`bad` as int))
print(is_err(0 as int))
```

The command prints the following result.

```text
true
false
```

### `text`

Convert a value to text.

Signature `fn(v: T): text`

```prpl
// reject: text()
print(text(12))
print(text(0))
```

The command prints the following result.

```text
12
0
```

### `assert`

Stop if the condition is false. This example continues because the sum is correct.

Signature `fn(cond: bool, msg?: text): void`

```prpl
// reject: assert()
assert(2 + 2 == 4, `wrong sum`)
print(`passed`)
assert(true)
```

The command prints the following result.

```text
passed
```

### `any`

Let the solver choose an arbitrary integer for the proof.

Signature `fn(): T`

```prpl
// reject: prove `invalid` { any(1) }
// command: prove
prove `identity` {
    let x: int = any()
    assert(x == x)
    let y: bool = any()
    assert(y == y)
}
```

The command prints the following result.

```text
PROVED identity: 2 obligation(s)
1 proved, 0 not proved
```

### `assume`

Restrict the values the solver considers before checking the assertion.

Signature `fn(cond: bool): void`

```prpl
// reject: prove `invalid` { assume(1) }
// command: prove
prove `positive` {
    let x: int = any()
    assume(x > 0)
    assert(x >= 1)
    assume(x >= 1)
    assert(x != 0)
}
```

The command prints the following result.

```text
PROVED positive: 2 obligation(s)
1 proved, 0 not proved
```

### `env`

Read a named environment variable. A missing variable returns null.

Signature `fn(key: text): text?`

```prpl
// reject: env()
// environment: PRPL_EXAMPLE=sample
print(env(`PRPL_EXAMPLE`))
print(len(env(`PRPL_EXAMPLE`)) > 0)
```

The command prints the following result.

```text
sample
true
```

### `now`

Read the monotonic clock in whole seconds.

Signature `fn(): int`

```prpl
// reject: now(1)
let start = now()
print(start >= 0)
print(now() >= start)
```

The command prints the following result.

```text
true
true
```

### `now_ms`

Read the monotonic clock in milliseconds.

Signature `fn(): int`

```prpl
// reject: now_ms(1)
let start = now_ms()
print(start >= 0)
print(now_ms() >= start)
```

The command prints the following result.

```text
true
true
```

### `now_ns`

Read the monotonic clock in nanoseconds.

Signature `fn(): int`

```prpl
// reject: now_ns(1)
let start = now_ns()
print(start >= 0)
print(now_ns() >= start)
```

The command prints the following result.

```text
true
true
```

### `sleep`

Request a delay in milliseconds. The VM simulates the delay.

Signature `fn(ms: int): void`

```prpl
// reject: sleep()
sleep(1)
print(`awake`)
sleep(0)
```

The command prints the following result.

```text
awake
```

### `sizeof`

Measure the storage size of a record in bytes.

Signature `fn(T): int`

```prpl
// reject: sizeof()
type Point = { x: u32, y: u32 }
print(sizeof(Point))
type Byte = { value: u8 }
print(sizeof(Byte))
```

The command prints the following result.

```text
8
1
```

### `offsetof`

Find the byte offset of a field within its record.

Signature `fn(T, field): int`

```prpl
// reject: offsetof()
type Point = { x: u32, y: u32 }
print(offsetof(Point, `y`))
print(offsetof(Point, `x`))
```

The command prints the following result.

```text
4
0
```

### `crc32`

Compute a CRC32 checksum over the first nine bytes.

Signature `fn(seed: int, bytes: int[], size: int): int`

```prpl
// reject: crc32()
print(crc32(0, [49, 50, 51, 52, 53, 54, 55, 56, 57], 9))
print(crc32(0, [], 0))
```

The command prints the following result.

```text
3421780262
0
```

### `fill`

Repeat a value to create a list with the requested length.

Signature `fn(count: int, value: T): T[]`

```prpl
// reject: fill()
print(fill(3, 7))
print(fill(0, 7))
```

The command prints the following result.

```text
[7, 7, 7]
[]
```

### `alloc_bytes`

Inspect the runtime allocation counter in bytes.

Signature `fn(): int`

```prpl
// reject: alloc_bytes(1)
let before = alloc_bytes()
let items = range(1, 4)
print(alloc_bytes() > before)
print(len(items))
```

The command prints the following result.

```text
true
3
```

### `matmul`

Multiply a row by a column to get a one-cell matrix.

Signature `fn(a: float[M, K], b: float[K, N]): float[M, N]`

```prpl
// reject: matmul()
print(matmul([[1.0, 2.0]], [[3.0], [4.0]]))
print(matmul([[0.0]], [[1.0]]))
```

The command prints the following result.

```text
[[11.0]]
[[0.0]]
```


## Properties and methods

Use a dot after a value to access a property or call a method.

| Type | Properties | Methods |
| --- | --- | --- |
| `text` | `len`, `byte_len`, `is_empty` | `chars`, `lines`, `chunks`, `upper`, `lower`, `trim`, `split`, `replace`, `contains`, `starts_with` |
| `text` | | `ends_with`, `slice`, `repeat`, `reverse` |
| `list` | `len`, `is_empty`, `first`, `last` | `get`, `slice`, `map`, `filter`, `reduce`, `find`, `some`, `every`, `contains`, `index_of` |
| `list` | | `take`, `drop`, `chunk`, `reverse`, `sort`, `unique`, `flatten`, `push`, `concat`, `join` |
| `list` | | `sum`, `min`, `max`, `enumerate`, `zip` |
| `int` | `abs`, `is_even`, `is_odd`, `sign` | `min`, `max`, `clamp`, `to_float`, `to_text` |
| `float` | `abs`, `floor`, `ceil`, `round`, `is_finite`, `is_nan` | `sqrt`, `clamp`, `to_int`, `to_text` |
| `bool` |  | `to_int`, `to_text` |
| `record` | `keys`, `values`, `len` | `entries`, `has`, `get`, `merge` |

## Standard modules

Use ``use `std/text` `` to import the text module.
This table lists registered members and backend target compatibility for every standard module.

| Module | Capability | VM | C11 | LLVM | WASM | GPU | Embedded | Registered members |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `std/bits` | None | Yes | Yes | Yes | Yes | Yes | Yes | `and`, `or`, `xor`, `not`, `shl`, `shr`, `rotl`, `rotr`, `popcount`, `clz`, `ctz`, `add_carry` |
| `std/bits` | | | | | | | | `sub_borrow`, `wrap_add`, `wrap_sub`, `wrap_mul` |
| `std/text` | None | Yes | Yes | Yes | Yes | - | Yes | `upper`, `lower`, `trim`, `split`, `byte_at`, `sha256`, `byte_len`, `replace`, `contains`, `starts_with`, `ends_with`, `slice` |
| `std/text` | | | | | | | | `join`, `fmt`, `url_encode`, `shell_escape`, `regex_escape` |
| `std/time` | None | Yes | Yes | Yes | Yes | - | Yes | `parse_rfc3339`, `parse_date`, `format_rfc3339`, `format_date`, `utc_now_ms`, `utc_now_ns`, `monotonic_ns`, `from_secs`, `from_hours`, `from_days`, `add_ms`, `diff_ms` |
| `std/time` | | | | | | | | `from_unix_secs`, `to_unix_secs`, `year`, `month`, `day`, `hour`, `minute`, `second` |
| `std/decimal` | None | Yes | Yes | Yes | Yes | - | Yes | `parse`, `add`, `sub`, `mul`, `div`, `round`, `cmp`, `from_int`, `to_float` |
| `std/iso` | None | Yes | Yes | Yes | Yes | - | Yes | `email`, `e164`, `country_code`, `currency`, `iban`, `uuid`, `uuid_v7`, `uuid_v4`, `url`, `ip_addr`, `semver` |
| `std/map` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `set`, `get`, `has`, `remove`, `keys`, `values`, `len`, `merge` |
| `std/set` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `from_list`, `add`, `remove`, `has`, `len`, `union`, `intersection`, `difference` |
| `std/buf` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `push`, `extend`, `len`, `is_empty`, `freeze`, `text_new`, `text_push`, `text_finish` |
| `std/bytes` | None | Yes | Yes | Yes | Yes | - | Yes | `from_text`, `to_text`, `to_hex`, `from_hex`, `len`, `slice`, `concat`, `eq`, `crc32`, `char_code`, `from_char_code` |
| `std/crypto` | None | Yes | Yes | Yes | Yes | - | Yes | `sha256`, `hmac_sha256`, `hkdf_sha256`, `encrypt`, `decrypt`, `constant_time_eq`, `random_hex` |
| `std/bpe` | None | Yes | Yes | Yes | Yes | - | - | `load`, `load_handle`, `vocab_size`, `encode`, `encode_with`, `encode_flat`, `decode`, `decode_with` |
| `std/encoding` | None | Yes | Yes | Yes | Yes | - | Yes |  |
| `std/csv` | None | Yes | Yes | Yes | Yes | - | Yes |  |
| `std/data` | None | Yes | Yes | Yes | Yes | - | - | `parse`, `format` |
| `std/json` | None | Yes | Yes | Yes | Yes | - | Yes | `parse`, `decode`, `format` |
| `std/stats` | None | Yes | Yes | Yes | Yes | - | Yes | `mean`, `median`, `variance`, `stddev` |
| `std/html` | None | Yes | Yes | Yes | Yes | - | Yes | `escape` |
| `std/queue` | None | Yes | Yes | Yes | Yes | - | Yes | `ring`, `push`, `pop`, `items`, `len`, `Ring` |
| `std/meta` | None | Yes | Yes | Yes | Yes | - | Yes | `version`, `author`, `about`, `license`, `git_rev`, `lock_sha256` |
| `std/once` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `is_set`, `set`, `get`, `get_or` |
| `std/regex` | fs:read | Yes | Yes | Yes | Yes | - | - | `is_match`, `is_match_i`, `find_all`, `replace`, `split`, `search_file`, `search_files` |
| `std/http` | net | Yes | Yes | Yes | Yes | - | - | `Router`, `route`, `app`, `openapi`, `json`, `text`, `sse`, `stream`, `params`, `with_params`, `get`, `post` |
| `std/http` | | | | | | | | `put`, `delete`, `request`, `fetch`, `fetch_stream`, `serve`, `serve_tls`, `serve_fixed`, `HttpError`, `Response` |
| `std/db` | fs:write | Yes | Yes | Yes | - | - | - | `query`, `query_with`, `exec`, `copy_in`, `listen`, `notify`, `redis`, `DbError` |
| `std/fs` | fs:read | Yes | Yes | Yes | Yes | - | - | `read`, `write`, `exists`, `is_dir`, `is_file`, `file_size`, `walk`, `walk_opts`, `is_stdin_pipe`, `is_stdout_tty`, `lock_directory`, `modified_seconds` |
| `std/fs` | | | | | | | | `sha256`, `safe_path` |
| `std/os` | exec | Yes | Yes | Yes | - | - | - | `env`, `args`, `run` |
| `std/board` | None | Yes | Yes | Yes | Yes | - | - | `open`, `get`, `put`, `get_or_make`, `delete`, `keys`, `len`, `Board` |
| `std/mem` | None | Yes | Yes | Yes | Yes | - | Yes | `limit`, `used`, `peak`, `rss_bytes`, `MemoryError` |
| `std/pool` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `release`, `acquire`, `len`, `capacity` |
| `std/gpu` | gpu | Yes | Yes | Yes | - | - | - | `run` |
| `std/testing` | None | Yes | Yes | Yes | Yes | - | - | `snapshot`, `tempdir`, `run`, `mock`, `mock_down` |
| `std/probe` | None | Yes | Yes | Yes | Yes | - | Yes | `steps`, `bytes` |
| `std/log` | None | Yes | Yes | Yes | Yes | - | - | `debug`, `info`, `warn`, `error`, `child`, `set_level` |

## Module examples

#### `std/bits`

Shift bits and combine two masks.

```prpl
use `std/bits`
print(bits.shl(1, 4))
print(bits.xor(7, 3))
```

The program prints the following result.

```text
16
4
```

#### `std/buf`

Build lists and join text chunks with an arena-backed buffer.

```prpl
use `std/buf`
let items = buf.extend(buf.push(buf.new(), 1), [2, 3])
let parts = buf.text_push(buf.text_push(buf.text_new(), `prpl-`), `v1`)
print(buf.freeze(items))
print(buf.text_finish(parts))
```

The program prints the following result.

```text
[1, 2, 3]
prpl-v1
```

#### `std/bytes`

Convert UTF-8 text to bytes, hex, and an IEEE CRC-32 checksum.

```prpl
use `std/bytes`
let raw = bytes.from_text(`123456789`)
let hex = bytes.to_hex(raw)
let decoded = bytes.from_hex(hex) or []
print(bytes.crc32(raw))
print(bytes.eq(raw, decoded))
```

The program prints the following result.

```text
3421780262
true
```

#### `std/crypto`

Derive a key with HKDF-SHA256 and seal data with ChaCha20-Poly1305.

```prpl
use `std/crypto`
let key = crypto.hkdf_sha256(`master`, `salt`, `session`, 32) or `err`
let nonce = `070000004041424344454647`
let sealed = crypto.encrypt(key, nonce, `hello-aead`, `v1`) or `err`
let opened = crypto.decrypt(key, nonce, sealed, `v1`) or `err`
let rejected = crypto.decrypt(key, nonce, sealed, `bad`) or `rejected`
print(opened)
print(rejected)
```

The program prints the following result.

```text
hello-aead
rejected
```

#### `std/csv`

Parse CSV text and validate each row before reading a field.

```prpl
use `std/csv`
type Reading = { id: int }
let rows = csv.parse(`id\n42\n`) as Reading[] or exit `invalid row`
print(rows[0].id)
```

The program prints the following result.

```text
42
```

#### `std/decimal`

Compute exact base-10 totals without binary floating-point drift.

```prpl
use `std/decimal`
let sum = decimal.add(`0.1`, `0.2`) or `err`
let share = decimal.div(`100.00`, `3`, 2) or `err`
print(sum)
print(share)
```

The program prints the following result.

```text
0.3
33.33
```

#### `std/encoding`

Encode and decode RFC 4648 Base64, Base64URL, Hex, and HTTP Basic Auth headers.

```prpl
use `std/encoding`
let b64 = encoding.base64_encode(`PRPL`)
let back = encoding.base64_decode(b64) or `err`
let url = encoding.base64url_encode(`a?b/c`)
let hex = encoding.hex_encode(`ok`)
let auth = encoding.basic_auth(`opencode`, `secret`)
print(`{back}:{url}:{hex}:{auth}`)
```

The program prints the following result.

```text
PRPL:YT9iL2M:6f6b:Basic b3BlbmNvZGU6c2VjcmV0
```

#### `std/html`

Escape HTML special characters before rendering untrusted text.

```prpl
use `std/html`
print(html.escape(`<script>"ok" & 'go'</script>`))
```

The program prints the following result.

```text
&lt;script&gt;&quot;ok&quot; &amp; &#x27;go&#x27;&lt;/script&gt;
```

#### `std/iso`

Validate standard email, IBAN, and SemVer values with recovery.

```prpl
use `std/iso`
let mail = iso.email(`ADA@EXAMPLE.COM`) or `invalid`
let iban = iso.iban(`DE89 3704 0044 0532 0130 00`) or `invalid`
let bad = iso.semver(`not-a-version`) or `rejected`
print(mail)
print(iban)
print(bad)
```

The program prints the following result.

```text
ADA@example.com
DE89370400440532013000
rejected
```

#### `std/json`

Decode and format JSON records deterministically.

```prpl
use `std/json`
let obj = json.decode(`\{"id":7,"ok":true}`) or {}
print(json.format(obj))
```

The program prints the following result.

```text
{"id":7,"ok":true}
```

#### `std/map`

Store, merge, and query ordered key-value maps.

```prpl
use `std/map`
let m = map.set(map.set(map.new(), `a`, 1), `b`, 2)
print(map.keys(m))
print(map.get(m, `b`))
```

The program prints the following result.

```text
["a", "b"]
2
```

#### `std/once`

Initialize a single-assignment cell once and keep the first value.

```prpl
use `std/once`
let c = once.set(once.set(once.new(), `ready`), `ignored`)
print(once.is_set(c))
print(once.get(c))
```

The program prints the following result.

```text
true
ready
```

#### `std/pool`

Reuse bounded objects in a fixed-capacity pool without leaks.

```prpl
use `std/pool`
let p = pool.release(pool.release(pool.new(2), `a`), `b`)
let got = pool.acquire(p)
print(got.value)
print(pool.len(got.pool))
```

The program prints the following result.

```text
b
1
```

#### `std/queue`

Keep only the newest elements in a fixed-size ring buffer.

```prpl
use `std/queue`
let q: Ring<int> = queue.ring(2)
queue.push(q, 10)
queue.push(q, 20)
queue.push(q, 30)
print(queue.items(q))
```

The program prints the following result.

```text
[20, 30]
```

#### `std/regex`

Match, replace, and split text in guaranteed linear time.

```prpl
use `std/regex`
print(regex.is_match(`[a-z]+-[0-9]+`, `item-42`))
print(regex.replace(`[0-9]+`, `a12b34`, `#`))
print(regex.split(`,[ ]*`, `x, y,  z`))
```

The program prints the following result.

```text
true
a#b#
["x", "y", "z"]
```

#### `std/set`

Deduplicate lists and compute ordered set operations.

```prpl
use `std/set`
let a = set.from_list([`x`, `y`, `x`])
let b = set.from_list([`y`, `z`])
print(set.union(a, b))
print(set.intersection(a, b))
```

The program prints the following result.

```text
["x", "y", "z"]
["y"]
```

#### `std/stats`

Compute deterministic summary statistics over numeric lists.

```prpl
use `std/stats`
print(stats.mean([10.0, 20.0, 30.0]))
print(stats.median([3.0, 1.0, 2.0]))
```

The program prints the following result.

```text
20.0
2.0
```

#### `std/text`

Convert mixed scripts with the same rules as the built-in functions.

```prpl
use `std/text`
print(text.upper(`Straße αя`))
print(text.lower(`İ ΟΣ ΟΣΑ`))
print(`ß`.upper())
print(`ΟΣ`.lower())
```

The program prints the following result.

```text
STRASSE ΑЯ
i̇ ος οσα
SS
ος
```

#### `std/time`

Parse RFC 3339 timestamps and format UTC calendar dates.

```prpl
use `std/time`
let ts = time.parse_rfc3339(`2026-12-20T09:15:00Z`) or 0
print(time.format_date(ts))
print(time.year(ts))
```

The program prints the following result.

```text
2026-12-20
2026
```
