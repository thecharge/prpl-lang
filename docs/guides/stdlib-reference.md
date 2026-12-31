# Built-Ins & Standard Library Reference

Use built-in functions directly. Import a module before calling its functions.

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

Signature `fn(path: text, shard?: int, total_shards?: int): stream<text> or IoError`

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

Read complete lines in blocks of 1024 bytes to 4 MiB. A longer line can extend the requested block. Each line including its ending must fit in 4 MiB. An oversized line reports its starting byte, counting from zero.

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

Signature `fn(xs: int[] | float[]): float`

```prpl
// reject: mean()
print(mean([1.0, 2.0]))
print(mean([0.0]))
print(mean([1, 2]))
```

The command prints the following result.

```text
1.5
0.0
1.5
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
let value = env(`PRPL_EXAMPLE`) or ``
print(len(value) > 0)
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
| `float` | `abs`, `floor`, `ceil`, `round`, `is_finite`, `is_nan` | `sqrt`, `min`, `max`, `clamp`, `to_int`, `to_text` |
| `bool` |  | `to_int`, `to_text` |
| `record` | `keys`, `values`, `len` | `entries`, `has`, `get`, `merge` |

## Standard modules

Use ``use `std/text` `` to import the text module.
This table lists registered members and backend target compatibility for every standard module.

| Module | Capability | VM | C11 | LLVM | WASM | GPU | Embedded | Registered members |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `std/fixed` | None | Yes | Yes | Yes | Yes | - | Yes | `from_int`, `from_float`, `to_int`, `to_float`, `add`, `sub`, `mul`, `div`, `clamp`, `relu_norm_q16` |
| `std/interpolate` | None | Yes | Yes | Yes | Yes | - | - | `linear`, `pchip` |
| `std/sparse` | None | Yes | Yes | Yes | Yes | - | - | `csr`, `matvec`, `cg` |
| `std/spatial` | None | Yes | Yes | Yes | Yes | - | - | `cdist`, `kdtree` |
| `std/ndimage` | None | Yes | Yes | Yes | Yes | - | - | `gaussian_filter`, `label` |
| `std/integrate` | None | Yes | Yes | Yes | Yes | - | - | `quad`, `solve_ivp` |
| `std/optimize` | None | Yes | Yes | Yes | Yes | - | - | `brentq`, `minimize`, `least_squares`, `curve_fit`, `root` |
| `std/plot` | None | Yes | Yes | Yes | Yes | - | - | `figure`, `subplots`, `axes`, `axis`, `xlim`, `xticks`, `xlabel`, `ylim`, `yticks`, `ylabel`, `title`, `text` |
| `std/plot` | | | | | | | | `legend`, `tight_layout`, `plot`, `scatter`, `bar`, `hist`, `boxplot`, `imshow`, `contour`, `errorbar`, `fill_between`, `scatter_matrix` |
| `std/plot` | | | | | | | | `linear_scale`, `log_scale`, `colorbar`, `save_svg`, `save_png`, `show` |
| `std/linalg` | None | Yes | Yes | Yes | Yes | - | - | `solve`, `det`, `norm`, `cholesky`, `qr`, `svd`, `lstsq`, `eigh` |
| `std/signal` | None | Yes | Yes | Yes | Yes | - | - | `convolve`, `fftconvolve`, `correlate`, `sosfilt`, `find_peaks` |
| `std/fft` | None | Yes | Yes | Yes | Yes | - | - | `fft`, `ifft`, `rfft`, `irfft` |
| `std/frame` | None | Yes | Yes | Yes | Yes | - | - | `group_fixed`, `read_parquet`, `to_parquet`, `rolling`, `describe`, `resample`, `pivot_table`, `melt`, `apply`, `astype`, `read_csv`, `to_csv` |
| `std/frame` | | | | | | | | `join`, `merge`, `groupby`, `agg`, `sum`, `mean`, `min`, `max`, `count`, `positions`, `unique`, `value_counts` |
| `std/frame` | | | | | | | | `sort_values`, `drop_duplicates`, `concat`, `Index`, `Categorical`, `column`, `new`, `values`, `isna`, `head`, `tail`, `iloc` |
| `std/frame` | | | | | | | | `loc`, `filter`, `select`, `drop`, `rename`, `assign`, `reset_index`, `copy`, `dropna`, `fillna`, `replace` |
| `std/array` | None | Yes | Yes | Yes | Yes | - | - | `quantize_sq8`, `save`, `load`, `sum`, `mean`, `var`, `std`, `min`, `max`, `argmin`, `argmax`, `cumsum` |
| `std/array` | | | | | | | | `quantile`, `sort`, `argsort`, `unique`, `dot`, `matmul`, `where`, `concatenate`, `stack`, `add`, `subtract`, `multiply` |
| `std/array` | | | | | | | | `divide`, `power`, `abs`, `sqrt`, `sin`, `cos`, `exp`, `log`, `clip`, `isnan`, `isfinite`, `astype` |
| `std/array` | | | | | | | | `ones`, `full`, `zeros_like`, `zeros`, `arange`, `linspace`, `meshgrid`, `diag`, `eye`, `default_rng`, `words`, `uniform` |
| `std/array` | | | | | | | | `normal`, `array`, `asarray`, `view`, `transpose`, `reverse`, `reshape`, `ravel`, `slice`, `take`, `mask`, `broadcast_to` |
| `std/array` | | | | | | | | `values`, `assign` |
| `std/math` | None | Yes | Yes | Yes | Yes | - | Yes | `abs`, `abs_f32`, `copysign`, `copysign_f32`, `floor`, `floor_f32`, `ceil`, `ceil_f32`, `trunc`, `trunc_f32`, `round_even`, `round_even_f32` |
| `std/math` | | | | | | | | `sqrt`, `sqrt_f32`, `cbrt`, `cbrt_f32`, `hypot`, `hypot_f32`, `fma`, `fma_f32`, `pow`, `pow_f32`, `exp`, `exp_f32` |
| `std/math` | | | | | | | | `expm1`, `expm1_f32`, `exp2`, `exp2_f32`, `log`, `log_f32`, `log1p`, `log1p_f32`, `log2`, `log2_f32`, `log10`, `log10_f32` |
| `std/math` | | | | | | | | `sin`, `sin_f32`, `cos`, `cos_f32`, `tan`, `tan_f32`, `asin`, `asin_f32`, `acos`, `acos_f32`, `atan`, `atan_f32` |
| `std/math` | | | | | | | | `atan2`, `atan2_f32`, `sinh`, `sinh_f32`, `cosh`, `cosh_f32`, `tanh`, `tanh_f32`, `asinh`, `asinh_f32`, `acosh`, `acosh_f32` |
| `std/math` | | | | | | | | `atanh`, `atanh_f32`, `erf`, `erf_f32`, `erfc`, `erfc_f32`, `gamma`, `gamma_f32`, `lgamma`, `lgamma_f32`, `nextafter`, `nextafter_f32` |
| `std/math` | | | | | | | | `ldexp`, `ldexp_f32`, `frexp`, `frexp_f32`, `pi`, `tau`, `e`, `round`, `fract`, `sign`, `clamp`, `lerp` |
| `std/math` | | | | | | | | `fmod`, `gcd`, `lcm`, `to_radians`, `to_degrees`, `is_nan`, `is_inf`, `is_finite`, `min`, `max`, `ln`, `powi` |
| `std/sort` | None | Yes | Yes | Yes | Yes | - | Yes | `radix`, `radix_parallel`, `unstable`, `stable`, `argsort`, `nth`, `topk`, `is_sorted` |
| `std/search` | None | Yes | Yes | Yes | Yes | - | Yes | `binary`, `lower_bound`, `upper_bound`, `interp`, `eytzinger_build`, `eytzinger`, `btree_build`, `btree`, `min_heap_push`, `min_heap_pop`, `topk` |
| `std/bits` | None | Yes | Yes | Yes | Yes | Yes | Yes | `and`, `or`, `xor`, `not`, `shl`, `shr`, `rotl`, `rotr`, `popcount`, `clz`, `ctz`, `add_carry` |
| `std/bits` | | | | | | | | `sub_borrow`, `wrap_add`, `wrap_sub`, `wrap_mul` |
| `std/text` | None | Yes | Yes | Yes | Yes | - | Yes | `upper`, `lower`, `trim`, `split`, `byte_at`, `sha256`, `byte_len`, `replace`, `contains`, `starts_with`, `ends_with`, `slice` |
| `std/text` | | | | | | | | `join`, `fmt`, `url_encode`, `shell_escape`, `regex_escape` |
| `std/time` | None | Yes | Yes | Yes | Yes | - | Yes | `instant`, `duration`, `plain_date`, `plain_time`, `plain_datetime`, `zoned`, `resolve`, `add_calendar_days`, `format`, `parse`, `parse_rfc3339`, `parse_date` |
| `std/time` | | | | | | | | `format_rfc3339`, `format_date`, `sample`, `utc_now_ms`, `utc_now_ns`, `monotonic_ns`, `from_ms`, `from_mins`, `add_days`, `from_secs`, `from_hours`, `from_days` |
| `std/time` | | | | | | | | `add_ms`, `diff_ms`, `from_unix_secs`, `to_unix_secs`, `year`, `month`, `day`, `hour`, `minute`, `second`, `weekday`, `day_of_year` |
| `std/time` | | | | | | | | `is_leap_year`, `days_in_month`, `add_months`, `add_years`, `sleep_ms` |
| `std/decimal` | None | Yes | Yes | Yes | Yes | - | Yes | `parse`, `add`, `sub`, `mul`, `div`, `round`, `cmp`, `from_int`, `to_float` |
| `std/iso` | None | Yes | Yes | Yes | Yes | - | - | `language_tag`, `ulid`, `cidr`, `mac_addr`, `hostname`, `mime_type`, `phone`, `iban_info`, `bic`, `bic_info`, `email_info`, `uuid_info` |
| `std/iso` | | | | | | | | `url_info`, `ip_info`, `semver_info`, `semver_compare`, `email`, `e164`, `country_code`, `currency`, `countries`, `country`, `currencies`, `currency_info` |
| `std/iso` | | | | | | | | `country_currencies`, `iban`, `uuid`, `uuid_v7`, `uuid_v4`, `url`, `ip_addr`, `semver`, `iso8601_duration_parse`, `iso8601_duration_format`, `iso8601_week_date`, `iso8601_ordinal_date` |
| `std/iso` | | | | | | | | `subdivision`, `language`, `mod97_compute`, `mod97_check`, `uuid_v5`, `ulid_new`, `ip_canonical`, `cidr_contains`, `semver_satisfies` |
| `std/map` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `set`, `get`, `has`, `remove`, `keys`, `values`, `len`, `merge` |
| `std/graph` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `add_node`, `add_edge`, `neighbors`, `affected`, `pack`, `len`, `scc`, `bidir_shortest_path` |
| `std/path` | None | Yes | Yes | Yes | Yes | - | Yes | `join`, `dirname`, `basename`, `ext`, `stem`, `normalize`, `is_abs`, `relative`, `split`, `with_ext`, `sep` |
| `std/set` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `from_list`, `add`, `remove`, `has`, `len`, `union`, `intersection`, `difference` |
| `std/buf` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `push`, `extend`, `len`, `is_empty`, `freeze`, `text_new`, `text_push`, `text_finish` |
| `std/bytes` | None | Yes | Yes | Yes | Yes | - | Yes | `from_text`, `to_text`, `to_hex`, `from_hex`, `len`, `slice`, `concat`, `eq`, `crc32`, `char_code`, `from_char_code` |
| `std/crypto` | None | Yes | Yes | Yes | Yes | - | Yes | `sha256`, `hmac_sha256`, `hkdf_sha256`, `encrypt`, `decrypt`, `constant_time_eq`, `random_hex`, `sha512`, `blake3`, `hmac_sha512`, `pbkdf2_sha256`, `aes256_gcm_encrypt` |
| `std/crypto` | | | | | | | | `aes256_gcm_decrypt`, `ed25519_keygen`, `ed25519_sign`, `ed25519_verify`, `x25519_keygen`, `x25519_shared_secret`, `random_bytes`, `jwt_sign_hs256`, `jwt_verify_hs256`, `jwt_eddsa_sign`, `jwt_eddsa_verify`, `jwks_export_ed25519` |
| `std/crypto` | | | | | | | | `jwks_verify_jwt`, `paseto_v4_public_sign`, `paseto_v4_public_verify`, `paseto_v4_local_encrypt`, `paseto_v4_local_decrypt` |
| `std/bpe` | None | Yes | Yes | Yes | Yes | - | - | `encode_pair`, `encode_literal`, `offsets`, `close`, `last_error`, `load`, `load_handle`, `vocab_size`, `encode`, `encode_with`, `encode_flat`, `decode` |
| `std/bpe` | | | | | | | | `decode_with` |
| `std/encoding` | None | Yes | Yes | Yes | Yes | - | Yes | `base64_encode`, `base64_decode`, `base64url_encode`, `base64url_decode`, `base32_encode`, `base32_decode`, `hex_encode`, `hex_decode`, `basic_auth` |
| `std/csv` | None | Yes | Yes | Yes | Yes | - | Yes | `parse`, `write` |
| `std/data` | None | Yes | Yes | Yes | Yes | - | - | `parse`, `format` |
| `std/json` | None | Yes | Yes | Yes | Yes | - | Yes | `parse`, `decode`, `format` |
| `std/stats` | None | Yes | Yes | Yes | Yes | - | `mean`, `median`, `variance`, `stddev` | `mean`, `median`, `variance`, `stddev`, `normal_cdf`, `zscore`, `pearsonr`, `ttest_ind`, `linregress`, `welford`, `mahalanobis_diag`, `centered_cos_i8` |
| `std/html` | None | Yes | Yes | Yes | Yes | - | Yes | `escape` |
| `std/queue` | None | Yes | Yes | Yes | Yes | - | Yes | `ring`, `push`, `pop`, `items`, `len`, `Ring` |
| `std/meta` | None | Yes | Yes | Yes | Yes | - | Yes | `version`, `author`, `about`, `license`, `git_rev`, `lock_sha256` |
| `std/once` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `is_set`, `set`, `get`, `get_or` |
| `std/cert` | None | Yes | Yes | Yes | Yes | - | - | `parse_pem`, `parse_der`, `inspect_pem`, `fingerprint_sha256`, `is_valid_at`, `verify_hostname`, `verify_chain`, `generate_self_signed`, `create_csr`, `sign_csr` |
| `std/compress` | None | Yes | Yes | Yes | Yes | - | Yes | `deflate`, `inflate`, `gzip`, `gunzip`, `zstd_compress`, `zstd_decompress` |
| `std/ui` | None | Yes | Yes | Yes | Yes | - | Yes | `tokens_load`, `tokens_resolve`, `tokens_css_vars`, `ansi_style`, `strip_ansi`, `term_width`, `term_height`, `text_node`, `box_node`, `row_node`, `col_node`, `render` |
| `std/ui` | | | | | | | | `UiNode` |
| `std/hid` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_report`, `decode_report`, `parse_descriptor`, `checksum` |
| `std/usb` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_setup`, `decode_setup`, `crc5`, `crc16` |
| `std/sdio` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_cmd`, `decode_cmd`, `crc7`, `block_crc16` |
| `std/ram` | None | Yes | Yes | Yes | Yes | - | Yes | `align_up`, `pool_layout`, `dma_checksum` |
| `std/ble` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_adv`, `decode_adv`, `send_adv`, `recv_adv` |
| `std/wifi` | None | Yes | Yes | Yes | Yes | - | Yes | `wpa2_pmk_hex`, `validate_ssid`, `send_frame`, `recv_frame` |
| `std/mqtt` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_publish`, `decode_publish`, `encode_connect`, `send_frame`, `recv_frame` |
| `std/coap` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_packet`, `decode_packet`, `send_packet`, `recv_packet` |
| `std/quic` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_varint`, `decode_varint`, `encode_initial_header`, `send_datagram`, `recv_datagram` |
| `std/grpc` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_frame`, `decode_frame`, `send_frame`, `recv_frame` |
| `std/rpc` | None | Yes | Yes | Yes | Yes | - | Yes | `encode_frame`, `decode_frame`, `new_traceparent`, `validate_traceparent` |
| `std/pqc` | None | Yes | Yes | Yes | Yes | - | Yes | `sha3_256`, `sha3_512`, `shake128`, `shake256`, `mlkem768_keygen`, `mlkem768_encaps`, `mlkem768_decaps`, `mlkem1024_keygen`, `mlkem1024_encaps`, `mlkem1024_decaps`, `mldsa65_keygen`, `mldsa65_sign` |
| `std/pqc` | | | | | | | | `mldsa65_verify`, `mldsa87_keygen`, `mldsa87_sign`, `mldsa87_verify`, `slh_dsa_keygen`, `slh_dsa_sign`, `slh_dsa_verify`, `slh_dsa_256f_keygen`, `slh_dsa_256f_sign`, `slh_dsa_256f_verify`, `lms_sha256_192_verify`, `x25519_mlkem768_keygen` |
| `std/pqc` | | | | | | | | `x25519_mlkem768_encaps`, `x25519_mlkem768_decaps`, `p384_mlkem1024_combine` |
| `std/regex` | fs:read | Yes | Yes | Yes | Yes | - | - | `is_match`, `is_match_i`, `find_all`, `replace`, `split`, `search_file`, `search_files` |
| `std/http` | net | Yes | Yes | Yes | Yes | - | - | `Router`, `route`, `app`, `openapi`, `json`, `text`, `file`, `parse_multipart`, `sse`, `stream`, `params`, `with_params` |
| `std/http` | | | | | | | | `get`, `post`, `put`, `patch`, `head`, `options`, `delete`, `request`, `fetch`, `fetch_stream`, `serve`, `serve_tls` |
| `std/http` | | | | | | | | `serve_fixed`, `url_decode`, `url_parse`, `url_format`, `url_resolve`, `query_parse`, `query_stringify`, `parse_cookies`, `set_cookie`, `cors_headers`, `ws_accept_key`, `ws_frame_encode` |
| `std/http` | | | | | | | | `ws_frame_decode`, `ws_upgrade`, `ws_send`, `ws_recv`, `ws_close`, `HttpError`, `Response` |
| `std/net` | net | Yes | Yes | Yes | - | - | - | `tcp_listen`, `tcp_accept`, `tcp_connect`, `tcp_read`, `tcp_write`, `tcp_close`, `tcp_set_nodelay`, `unix_listen`, `unix_accept`, `unix_connect`, `tls_connect`, `udp_bind` |
| `std/net` | | | | | | | | `udp_send_to`, `udp_recv_from`, `udp_close`, `dns_lookup`, `local_addr`, `NetError` |
| `std/db` | fs:write | Yes | Yes | Yes | - | - | - | `query`, `query_with`, `exec`, `copy_in`, `listen`, `notify`, `redis`, `DbError` |
| `std/fs` | fs:read | Yes | Yes | Yes | Yes | - | - | `read`, `write`, `exists`, `is_dir`, `is_file`, `file_size`, `walk`, `walk_opts`, `is_stdin_pipe`, `is_stdout_tty`, `lock_directory`, `modified_seconds` |
| `std/fs` | | | | | | | | `sha256`, `safe_path`, `list_entries`, `list_names`, `stat_entry`, `mkdir`, `mkdir_all`, `remove`, `remove_all`, `rename`, `copy`, `append` |
| `std/fs` | | | | | | | | `read_bytes`, `write_bytes`, `readlink`, `symlink`, `canonicalize`, `chmod`, `temp_dir`, `temp_file`, `truncate`, `hard_link`, `flush`, `seek` |
| `std/os` | exec | Yes | Yes | Yes | - | - | - | `env`, `args`, `run`, `run_opts`, `env_all`, `set_env`, `unset_env`, `cwd`, `chdir`, `pid`, `ppid`, `uid` |
| `std/os` | | | | | | | | `gid`, `hostname`, `platform`, `arch`, `cpu_count`, `exit`, `stdout_write`, `stderr_write`, `stdin_read_all`, `stdin_read_bytes` |
| `std/board` | None | Yes | Yes | Yes | Yes | - | - | `open`, `get`, `put`, `get_or_make`, `delete`, `keys`, `len`, `Board` |
| `std/mem` | None | Yes | Yes | Yes | Yes | - | Yes | `limit`, `used`, `peak`, `rss_bytes`, `MemoryError` |
| `std/pool` | None | Yes | Yes | Yes | Yes | - | Yes | `new`, `release`, `acquire`, `len`, `capacity` |
| `std/gpu` | gpu | Yes | Yes | Yes | - | - | - | `run`, `dispatch` |
| `std/testing` | None | Yes | Yes | Yes | Yes | - | - | `snapshot`, `tempdir`, `run`, `mock`, `mock_down` |
| `std/probe` | None | Yes | Yes | Yes | Yes | - | Yes | `steps`, `bytes` |
| `std/log` | None | Yes | Yes | Yes | Yes | - | - | `debug`, `info`, `warn`, `error`, `child`, `set_level` |

## Choosing a precision

See the [scalar math checks](../../site/benchmarks.html#scalar-math) for the tested inputs, error bounds and execution targets.

Use `math.hypot(3.0, 4.0)` to compute a length from perpendicular sides. It returns 5.0.
The plain name uses 64-bit floats. Use `math.hypot_f32` to round both inputs and the result to 32 bits.
Both methods return a PRPL float. The narrower method can lose information before it computes the length.

Use `math.fma(x, y, z)` to compute x times y plus z with one rounding.
Use radians for `math.sin`, `math.cos` and `math.tan`.
Keep prices in Decimal until you choose to convert them with `float`.
The browser runs these methods in the WASM VM. Freestanding targets reject this module.
Eight binary32 methods also work on arrays in [WebGPU kernels](gpu-and-embedded.md#check-binary32-math).

The cable example below starts with a 3 metre rise and a 4 metre run.
Follow the values to see why you need to order 6 metres.

```mermaid
flowchart LR
  Rise["Rise 3 m"] --> Length["hypot gives 5 m"]
  Run["Run 4 m"] --> Length
  Length --> Slack["fma adds 10% for 5.5 m"]
  Slack --> Order["ceil rounds up to 6 m"]
```

## Module examples

#### `std/array`

Read the newest sensor values first. Replay the same simulation by keeping its seed and choosing a start and count.

```prpl
use `std/array` as num
let readings = [[10, 11, 12], [20, 21, 22]]
let matrix = num.array(readings)
let newest = num.reverse(matrix, 1)
print(matrix.shape, matrix.transfer)
print(newest.strides, newest.transfer)
print(num.values(newest))
print(readings)
let last = num.slice(matrix, 1, 2, 0, -1)
let samples = num.ravel(last)
print(samples.transfer, num.values(samples))
print(num.reshape(samples, [2, -1]).shape)
print(num.values(num.take(samples, [0, -1])))
print(num.values(num.mask(samples, [true, false, true, false])))
let baseline = num.broadcast_to(num.array([10]), [4])
print(baseline.strides, num.values(baseline))
let times = num.arange(0, 6, 2)
let heights = num.linspace(0.0, 1.0, 2, true)
let grid = num.meshgrid(times, heights, `xy`)
print(grid.x.shape, num.values(grid.x), num.values(grid.y))
print(num.zeros(grid.x.shape).shape)
print(num.values(num.diag(times, 0)))
print(num.values(num.eye(2, 3)))
let small = num.astype(matrix, `i32`)
let swapped = num.transpose(num.asarray(small))
print(swapped.shape, swapped.strides, swapped.transfer)
print(num.values(num.ones([2], `u8`)))
print(num.values(num.full([3], -1, `i8`)))
let residual = num.zeros_like(num.astype(heights, `f32`))
print(residual.dtype, num.values(residual))
let history = num.concatenate(matrix, matrix, 0)
let today = num.take(history, [0, 1, 2])
let delta = num.subtract(today, 11)
let squared = num.power(delta, 2)
let magnitude = num.sqrt(squared)
print(num.values(num.abs(delta)), num.values(magnitude))
let bounded = num.clip(num.add(delta, 1), 0, 1)
let chosen = num.where([true, true, false], bounded, 0)
print(num.values(num.stack(bounded, chosen, 1)))
let half = num.divide(delta, 2.0)
let angle = num.multiply(half, 3.141592653589793)
print(num.values(num.sin(angle)), num.isfinite(num.cos(angle)))
let logs = num.log(num.exp(half))
print(num.isnan(logs), num.isfinite(logs))
print(num.values(num.sum(matrix, 0)))
print(num.values(num.cumsum(matrix, 1)))
print(num.values(num.mean(matrix, 1)))
print(num.values(num.min(matrix, 1)), num.values(num.max(matrix, 1)))
print(num.values(num.argmin(matrix, 1)), num.values(num.argmax(matrix, 1)))
print(num.values(num.var(matrix, 1, 1)), num.values(num.std(matrix, 1, 1)))
print(num.values(num.quantile(matrix, 0.5, 1)))
print(num.values(num.sort(newest, 1)), num.values(num.argsort(newest, 1)))
let frequencies = num.unique(num.array([4, 2, 4]))
print(num.values(frequencies.values), num.values(frequencies.counts))
print(num.values(num.dot(times, times)))
print(num.values(num.matmul(matrix, num.transpose(matrix))))
let payload = num.save(num.astype(num.array([3, 4]), `i32`))
let restored = num.load(payload)
print(len(payload), restored.dtype, num.values(restored))
print(num.quantize_sq8([-2.0, -0.5, 0.0, 0.5, 2.0], -1.0, 1.0))
let stream = num.default_rng(17)
print(num.words(stream, 0, 3))
print(num.words(stream, 1, 2))
print(num.uniform(stream, 0, 1))
print(len(num.normal(stream, 0, 64)))
```

The program prints the following result.

```text
[2, 3] copied
[24, -8] shared
[12, 11, 10, 22, 21, 20]
[[10, 11, 12], [20, 21, 22]]
copied [12, 11, 22, 21]
[2, 2]
[12, 21]
[12, 22]
[0] [10, 10, 10, 10]
[2, 3] [0, 2, 4, 0, 2, 4] [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
[2, 3]
[0, 0, 0, 0, 2, 0, 0, 0, 4]
[1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
[3, 2] [4, 12] shared
[1, 1]
[-1, -1, -1]
f32 [0.0, 0.0]
[1, 0, 1] [1.0, 0.0, 1.0]
[0, 0, 1, 1, 1, 0]
[-1.0, 0.0, 1.0] [true, true, true]
[false, false, false] [true, true, true]
[30, 32, 34]
[10, 21, 33, 20, 41, 63]
[11.0, 21.0]
[10, 20] [12, 22]
[0, 0] [2, 2]
[1.0, 1.0] [1.0, 1.0]
[11.0, 21.0]
[10, 11, 12, 20, 21, 22] [2, 1, 0, 2, 1, 0]
[2, 4] [1, 2]
[20]
[365, 695, 695, 1325]
136 i32 [3, 4]
[-127, -63, 0, 64, 127]
[2156164592, 1681194850, 1410165815]
[1681194850, 1410165815]
[0.502021189821688]
64
```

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

#### `std/fft`

Separate a steady two-watt load from a one-watt alternating signal and restore each reading.

```prpl
use `std/fft`

let watts = [3.0, 1.0, 3.0, 1.0]
let bins = fft.rfft(watts)
print(bins.real)
print(fft.irfft(bins.real, bins.imag, watts.len))
let wave = fft.fft([0.0, 0.0], [1.0, -1.0])
print(wave.imag)
let original = fft.ifft(wave.real, wave.imag)
print(original.imag)
```

The program prints the following result.

```text
[8.0, 0.0, 4.0]
[3.0, 1.0, 3.0, 1.0]
[0.0, 2.0]
[1.0, -1.0]
```

#### `std/frame`

Keep missing readings separate from real zeroes. Choose rows by station label or position.

```prpl
use `std/frame` as df

let stations = df.Index([`bay`, `hill`, `hill`, `lake`])
let counts = df.column(`count`, `i64`, [0, 9, 0, 7], [true, true, false, true])
let notes = df.column(`note`, `text`, [``, `sun`, ``, `rain`], [true, true, false, true])
let readings = df.new(stations, [`note`, `count`], [counts, notes])
print(readings.rows, readings.names)
print(df.values(readings, `count`), df.isna(readings, `count`))
let hills = df.loc(readings, `hill`, `hill`)
print(hills.index, df.values(hills, `note`))
print(df.iloc(readings, -2, 4).index)
print(df.head(readings, 10).index, df.tail(readings, -1).index)
let valid = df.filter(readings, [true, true, false, true])
let view = df.select(valid, [`count`, `note`])
print(view.names, df.values(view, `count`))
let revised = df.rename(df.drop(view, `note`), `count`, `total`)
print(revised.names, readings.names)
let zones = df.Categorical([`west`, `east`, `west`], [`east`, `west`, `north`])
print(zones.categories, zones.codes)

print(df.positions(stations, `hill`))
let indexed = df.reset_index(readings, `station`)
print(df.values(df.unique(indexed, `station`), `station`))
let totals = df.value_counts(indexed, `station`, true)
print(df.values(totals, `value`), df.values(totals, `count`))
print(df.sort_values(readings, `count`, true).index)
let joined = df.concat(df.head(readings, 2), df.tail(readings, 2))
print(df.values(df.drop_duplicates(df.reset_index(joined, `name`), [`name`], `last`), `name`))
print(df.dropna(readings, [`count`]).index)
let filled = df.fillna(readings, `count`, -1)
print(df.values(filled, `count`), df.values(readings, `count`))
let site = df.column(`site`, `i32`, [1, 2, 2, 3], [true, true, true, true])
let numbered = df.assign(indexed, site)
print(numbered.names, numbered.index)
let corrected = df.replace(df.copy(readings), `count`, 9, 10)
print(df.values(corrected, `count`))

let groups = df.groupby(indexed, [`station`], true)
print(groups.sizes, df.values(df.count(groups, `count`), `count`), df.values(df.sum(groups, `count`), `sum`))
print(df.values(df.mean(groups, `count`), `mean`), df.values(df.min(groups, `count`), `min`), df.values(df.max(groups, `count`), `max`))
print(df.agg(groups, `count`, [`count`, `sum`, `mean`]).names)

let regions = df.new([`bay`, `hill`, `lake`], [`region`], [df.column(`region`, `i32`, [1, 2, 3], [true, true, true])])
let enriched = df.join(readings, regions, `left`)
print(enriched.index, df.values(enriched, `region`))
let matched = df.merge(indexed, df.reset_index(regions, `station`), [`station`], `inner`)
print(matched.names, df.values(matched, `region`))

let chunks = [`ms,station,litres\n1743285600000,bay,3\n1743289200000,hill,`, `2\n1743292800000,bay,5`]
let samples = df.read_csv(chunks, [`i64`, `text`, `text`], `NA`)
let litres = df.astype(samples, `litres`, `i64`)
let scaled = df.rename(df.apply(litres, `litres`, `i64`, `i64`, n => n * 1000), `litres`, `ml`)
let daily = df.resample(scaled, `ms`, `ml`, `day`, `Europe/Sofia`, `sum`)
print(daily.index, df.values(daily, `ml`))
let window = df.rolling(litres, `litres`, 2, 1, `mean`, df.head(litres, 0))
print(df.values(window.result, `litres`), window.carry.rows)
let summary = df.describe(litres, [`litres`])
print(df.values(df.loc(summary, `25%`, `75%`), `litres`))
let by_time = df.pivot_table(litres, `ms`, `station`, `litres`, `sum`)
let long = df.melt(df.reset_index(by_time, `ms`), [`ms`], [`bay`, `hill`])
let observed = df.dropna(long, [`value`])
let csv = df.to_csv(observed, `NA`)
let copy = df.read_csv([csv], [`i64`, `text`, `i64`], `NA`)
print(df.values(copy, `variable`), df.values(copy, `value`))

let archived = df.to_parquet(litres)
let projected = df.read_parquet(archived, [`litres`])
print(projected.names, df.values(projected, `litres`))

let batch = df.group_fixed(`bay;1.2\nhill;0.0\nbay;-0.1`, `;`, 1)
for row in batch.groups { print(row.key, row.total, row.count) }
let rejected = df.group_fixed(`bay;1.2\nhill;?`, `;`, 1)
print(rejected.error_row, rejected.groups.len)
```

The program prints the following result.

```text
4 ["note", "count"]
[0, 9, 0, 7] [false, false, true, false]
["hill", "hill"] ["sun", ""]
["hill", "lake"]
["bay", "hill", "hill", "lake"] ["hill", "hill", "lake"]
["count", "note"] [0, 9, 7]
["total"] ["note", "count"]
["east", "west", "north"] [1, 0, 1]
[1, 2]
["bay", "hill", "lake"]
["hill", "bay", "lake"] [2, 1, 1]
["bay", "lake", "hill", "hill"]
["bay", "hill", "lake"]
["bay", "hill", "lake"]
[0, 9, -1, 7] [0, 9, 0, 7]
["station", "note", "count", "site"] [0, 1, 2, 3]
[0, 10, 0, 7]
[1, 2, 1] [1, 1, 1] [0, 9, 7]
[0.0, 9.0, 7.0] [0, 9, 7] [0, 9, 7]
["station", "count", "sum", "mean"]
["bay", "hill", "hill", "lake"] [1, 2, 2, 3]
["station", "note", "count", "region"] [1, 2, 2, 3]
["2025-03-30"] [10000]
[3.0, 2.5, 3.5] 1
[2.5, 3.0, 4.0]
["bay", "bay", "hill"] [3, 5, 2]
["litres"] [3, 2, 5]
bay 11 2
hill 0 1
2 0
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

#### `std/integrate`

A pump delivers two liters per minute. Integrate its flow over three minutes. Then solve the same tank's rate equation from one liter.

```prpl
use `std/integrate` as calc

fn flow(t: float): float {
    return 2.0
}

fn rate(t: float, volume: float): float {
    return flow(t)
}

let added = calc.quad(flow, 0.0, 3.0, 1.0e-10, 32)
let tank = calc.solve_ivp(rate, 0.0, 3.0, 1.0, 1.0e-10, 32)
print(round(added.value))
print(round(tank.values[tank.steps]))
```

The program prints the following result.

```text
6
7
```

#### `std/interpolate`

Estimate a sensor reading halfway between two measurements. A flat interval stays flat with a shape-preserving cubic.

```prpl
use `std/interpolate` as curve

let minutes = [0.0, 2.0, 4.0]
let readings = [2.0, 6.0, 6.0]
print(curve.linear(minutes, readings, 1.0))
let queries = [0.0, 1.0, 2.0, 3.0, 4.0]
print(curve.pchip(minutes, readings, queries))
```

The program prints the following result.

```text
4.0
[2.0, 4.75, 6.0, 6.0, 6.0]
```

#### `std/iso`

Look up a country and its currency history. Keep missing precision distinct from zero.

```prpl
use `std/iso`
let bg = iso.country(iso.CountryCode.BG) or exit
let euro = iso.currency_info(iso.CurrencyCode.EUR) or exit
let history = iso.country_currencies(bg.code) or exit
let yen = iso.currency_info(`JPY`) or exit
let gold = iso.currency_info(`XAU`) or exit
print(bg.name, bg.alpha3, bg.numeric)
print(euro.name, euro.minor_units)
for period in history {
    if period.currency == `BGN` {
        print(period.currency, period.to)
    }
}
print(yen.minor_units, gold.minor_units)
print(iso.countries().len, iso.currencies().len)
let missing = iso.country(`ZZ`)
if missing is ValidationError {
    print(missing.path)
    let corrected = iso.country(`BG`) or exit
    print(corrected.name)
}
let invalid_mail = iso.email_info(`ada@`)
if invalid_mail is ValidationError {
    print(invalid_mail.path)
    let repaired = iso.email_info(`ada@EXAMPLE.COM`) or exit
    print(repaired.domain)
}
let mail = iso.email(`ADA@EXAMPLE.COM`) or `invalid`
let iban = iso.iban(`DE89 3704 0044 0532 0130 00`) or `invalid`
let bad = iso.semver(`not-a-version`) or `rejected`
print(mail)
print(iban)
print(bad)
```

The program prints the following result.

```text
Bulgaria BGR 100
Euro 2
BGN 2026-01-31
0 null
249 178
ZZ
Bulgaria
email_info
example.com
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

#### `std/linalg`

Solve two equations for two unknowns. The first equation fixes the second unknown at two.

```prpl
use `std/linalg` as la

let a = [[0.0, 2.0], [1.0, 3.0]]
let b = [4.0, 7.0]
print(la.solve(a, b))
print(la.det([[0.0, 1.0], [1.0, 0.0]]))
print(la.norm([3.0, 4.0]))
print(la.cholesky([[4.0, 2.0], [2.0, 2.0]]))
let factors = la.qr([[1.0, 1.0], [0.0, 1.0]])
print(factors.q, factors.r)
let fit = la.lstsq([[1.0], [1.0]], [2.0, 2.0])
print(fit.rank)
let singular = la.svd([[3.0, 0.0], [0.0, -2.0]])
print(singular.s)
let eigen = la.eigh([[1.0, 0.0], [0.0, 1.0]])
print(eigen.values)
```

The program prints the following result.

```text
[1.0, 2.0]
-1.0
5.0
[[2.0, 0.0], [1.0, 1.0]]
[[-1.0, 0.0], [0.0, -1.0]] [[-1.0, -1.0], [0.0, -1.0]]
1
[3.0, 2.0]
[1.0, 1.0]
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

#### `std/math`

Measure a cable from a 3 metre rise and a 4 metre run. Add 10 percent slack and round up.

```prpl
use `std/math`
let length = math.hypot(3.0, 4.0)
let order = math.ceil(math.fma(length, 0.1, length))
print(length, order)
```

The program prints the following result.

```text
5.0 6.0
```

#### `std/ndimage`

Count bright regions. The two corners touch only when diagonal steps count. Start with zero smoothing to preserve the original pixels.

```prpl
use `std/ndimage` as image

let pixels = [[1.0, 0.0], [0.0, 1.0]]
let original = image.gaussian_filter(pixels, 0.0, `reflect`)
let direct = image.label(original, 4)
let diagonal = image.label(original, 8)
print(direct.labels)
print(direct.count)
print(diagonal.labels)
print(diagonal.count)
```

The program prints the following result.

```text
[[1, 0], [0, 2]]
2
[[1, 0], [0, 1]]
1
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

#### `std/optimize`

A sensor reads one unit at rest. Fit a straight line to three observations. Find the input that makes the fitted reading equal five.

```prpl
use `std/optimize` as opt

fn reading(x: float, p: float[]): float {
    return p[0] * x + p[1]
}

let samples = [0.0, 1.0, 2.0]
let observed = [1.0, 3.0, 5.0]
let fit = opt.curve_fit(reading, samples, observed, [0.0, 0.0], 1.0e-8, 64)
let p = fit.solution
print(round(p[0]))
print(round(p[1]))
let found = opt.brentq(x => reading(x, p) - 5.0, 0.0, 3.0, 1.0e-10, 64)
print(round(found.root))
```

The program prints the following result.

```text
2
1
2
```

#### `std/plot`

Compare two series in the same units. Keep the missing reading as a gap. Save the drawing as SVG text and PNG bytes.

```prpl
use `std/plot` as p
use `std/frame` as df

let canvas = p.figure(8.0, 4.0, 100, `#ffffff`)
let panels = p.subplots(canvas, 1, 2)
let left = p.axes(panels, 0)
let timed = p.xlim(left, 0.0, 4.0)
let ranged = p.ylim(timed, 0.0, 10.0)
let ticks = p.xticks(ranged, [0.0, 2.0, 4.0], [`0`, `2`, `4`])
let scale = p.yticks(ticks, [0.0, 5.0, 10.0], [`0`, `5`, `10`])
let named = p.title(scale, `Sofia`)
let time = p.xlabel(named, `Time (s)`)
let height = p.ylabel(time, `Height (m)`)
let samples = p.plot(height, [0.0, 1.0, 2.0, 3.0, 4.0], [2.0, 4.0, null, 6.0, 8.0], `Sensor`, `#1646be`)
let checks = p.scatter(samples, [1.0, 3.0], [4.1, 6.1], `Manual`, [`#b33712`, `#098367`])
let note = p.text(checks, 2.0, 5.0, `Gap`)
let key = p.legend(note)
let first = p.tight_layout(key)
let right = p.axes(first, 1)
let frame = p.axis(p.ylim(p.xlim(right, 0.0, 3.0), -2.0, 4.0), `equal`)
let bars = p.bar(frame, [1.0, 2.0], [-1.0, 3.0], `Change`, `#315bc2`)
let ranges = p.errorbar(bars, [1.0, 2.0], [-1.0, 3.0], [0.2, 0.5], `Uncertainty`, `#202530`)
let chart = p.title(ranges, `Change in height (m)`)
let svg = p.save_svg(chart)
print(canvas.width, canvas.height, chart.columns, svg.len > 0)
let screen = p.linear_scale(3.0, 0.0, 10.0, 0.0, 100.0, false)
print(screen, p.linear_scale(screen, 0.0, 10.0, 0.0, 100.0, true))
print(p.log_scale(10.0, 1.0, 100.0, 0.0, 100.0, false))
let distribution = p.ylim(p.xlim(canvas, 0.0, 10.0), 0.0, 4.0)
let readings = [2.0, 4.0, 6.0, 8.0]
let counts = p.hist(distribution, readings, [0.0, 5.0, 10.0], `Count`, `#204db4`)
let summary = p.boxplot(ranged, readings, `Height`, `#7948a9`)
let interval = p.fill_between(ranged, [0.0, 1.0], [1.8, 3.8], [2.2, 4.2], `Band`, `#a6c2ff`)
let grid = [[2.0, 4.0], [6.0, 8.0]]
let image = p.imshow(canvas, grid, 2.0, 8.0)
let level = p.contour(image, grid, 5.0, `5 m`, `#101010`)
let heat = p.colorbar(level)
print(p.save_svg(counts).len > 0, p.save_svg(summary).len > 0, p.save_svg(interval).len > 0, p.save_svg(heat).len > 0)
let readings_table = df.read_csv([`seconds,height\n0,2.0\n1,4.0\n2,NA\n3,6.0\n4,8.0`], [`i32`, `f64`], `NA`)
let pairs = p.scatter_matrix(canvas, readings_table, [`height`, `seconds`])
let page = p.show(pairs)
print(pairs.rows, pairs.columns, page.len > 0)
let png = p.save_png(chart)
print(png[0], png[1], png[2], png[3])
```

The program prints the following result.

```text
800 400 2 true
30.0 3.0
50.0
true true true true
2 2 true
137 80 78 71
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

#### `std/signal`

Smooth two batches of readings. Keep the final filter state so the next batch starts with the previous reading.

```prpl
use `std/signal`

let weights = [0.5, 0.5]
let readings = [2.0, 6.0, 4.0, 0.0]
print(signal.convolve(readings, weights, `valid`))
print(signal.correlate([1.0, 2.0], [3.0, 4.0], `full`))
print(signal.find_peaks([0.0, 2.0, 2.0, 2.0, 0.0]))
let filter = [[0.5, 0.5, 0.0, 1.0, 0.0, 0.0]]
let first = signal.sosfilt(filter, readings[..2], [[0.0, 0.0]])
let second = signal.sosfilt(filter, readings[2..], first.state)
print(first.values, second.values)
print(signal.fftconvolve([1.0, 2.0], [1.0, 1.0], `full`))
```

The program prints the following result.

```text
[4.0, 5.0, 2.0]
[4.0, 11.0, 6.0]
[2]
[1.0, 4.0] [5.0, 2.0]
[1.0, 3.0, 2.0]
```

#### `std/sparse`

Two routes connect the same stations. Add their weights before multiplying by passenger counts. Solve a diagonal system to recover the inputs.

```prpl
use `std/sparse` as sp

let routes = sp.csr(2, 2, [0, 0], [1, 1], [2.0, 3.0])
print(routes.data)
print(sp.matvec(routes, [1.0, 2.0]))
let fares = sp.csr(2, 2, [0, 1], [0, 1], [2.0, 3.0])
let ticket_counts = sp.cg(fares, [4.0, 9.0], 1.0e-12, 4)
print(ticket_counts.solution)
print(ticket_counts.iterations)
print(ticket_counts.residual)
```

The program prints the following result.

```text
[5.0]
[10.0, 0.0]
[2.0, 3.0]
1
0.0
```

#### `std/spatial`

Measure a walk on a grid. Then find the closest station on a straight line. Station numbers start at zero.

```prpl
use `std/spatial` as geo

print(geo.cdist([[0.0, 0.0]], [[3.0, 4.0]]))
let stations = [[0.0], [2.0], [7.0]]
let closest = geo.kdtree(stations, [[3.0], [1.0]])
print(closest.indices)
print(closest.distances)
```

The program prints the following result.

```text
[[5.0]]
[1, 0]
[1.0, 1.0]
```

#### `std/stats`

Fit a line through three readings. Each step raises the reading by two, starting at one.

```prpl
use `std/stats`

print(stats.mean([10.0, 20.0, 30.0]))
print(stats.median([3.0, 1.0, 2.0]))
print(stats.median([4.0, 1.0, 3.0, 2.0]))
let steps = [0.0, 1.0, 2.0]
let readings = [1.0, 3.0, 5.0]
let line = stats.linregress(steps, readings)
print(line.slope, line.intercept)
let relation = stats.pearsonr(steps, readings)
print(relation.statistic)
let comparison = stats.ttest_ind([1.0, 3.0], [0.0, 2.0, 4.0])
print(comparison.statistic, comparison.pvalue)
print(stats.zscore([1.0, 3.0]))
print(stats.normal_cdf(0.0))
```

The program prints the following result.

```text
20.0
2.0
2.5
2.0 1.0
1.0
0.0 1.0
[-1.0, 1.0]
0.5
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

Parse RFC 3339 timestamps and reschedule a noon appointment in Sofia.

```prpl
use `std/time`
let ts = time.parse_rfc3339(`2026-12-20T09:15:00Z`) or exit
print(time.format_date(ts))
print(time.year(ts))
let tomorrow = time.add_days(ts, 1) or exit
print(time.format_rfc3339(tomorrow))
let zone = `Europe/Sofia`
let pattern = `%d/%m/%Y %H:%M %z`
let utc = time.parse_rfc3339(`2026-01-15T12:05:00Z`) or exit
let local = time.format(utc, zone, pattern) or exit
print(local)
let recovered = time.parse(local, zone, pattern, `reject`) or exit
print(time.format_rfc3339(recovered))
let appointment = time.plain_datetime(`2026-03-28T12:00:00`) or exit
let start = time.resolve(appointment.local_ms, zone, `reject`) or exit
let next = time.add_calendar_days(start, 1, zone, `reject`) or exit
let day = time.duration(24, `h`) or exit
print(time.format(next, zone, pattern) or exit)
print(time.format(time.add_ms(start, day.elapsed_ms), zone, pattern) or exit)
```

The program prints the following result.

```text
2026-12-20
2026
2026-12-21T09:15:00Z
15/01/2026 14:05 +02:00
2026-01-15T12:05:00Z
29/03/2026 12:00 +03:00
29/03/2026 13:00 +03:00
```

## Look up and validate identifiers

Import `std/iso`. The [country example](#std-iso) shows when to use a lookup.
The VM, native C11, optimized C11, LLVM and browser VM run the examples covering these calls.
Embedded targets still need a separate check.
A valid format alone cannot confirm account ownership, mailbox access or phone service.

| Call and result | What PRPL checks or returns |
| --- | --- |
| `iso.language_tag(raw: text): text or ValidationError` | Check an ASCII language of two or three letters with optional script and region. |
| `iso.ulid(raw: text): text or ValidationError` | Check 26 Crockford digits and reject overflow before converting to uppercase. |
| `iso.cidr(raw: text): text or ValidationError` | Check an IPv4 or IPv6 address and its prefix length without masking host bits. |
| `iso.mac_addr(raw: text): text or ValidationError` | Normalize six hexadecimal octets with consistent colon or hyphen separators. |
| `iso.hostname(raw: text): text or ValidationError` | Lowercase an ASCII DNS host with labels of up to 63 characters. |
| `iso.mime_type(raw: text): text or ValidationError` | Check a type and subtype without parameters and return lowercase text. |
| `iso.phone(raw: text): Phone or ValidationError` | Separate an assigned geographic calling code from the remaining digits. |
| `iso.iban_info(raw: text): Iban or ValidationError` | Return the assigned country, check digits and basic account number after Mod-97 validation. |
| `iso.bic(raw: text): text or ValidationError` | Normalize an 8 or 11 character business identifier with an assigned country. |
| `iso.bic_info(raw: text): Bic or ValidationError` | Read a business identifier with an optional branch. |
| `iso.email_info(raw: text): Email or ValidationError` | Preserve the local part and lowercase the domain of a simple ASCII mailbox. |
| `iso.uuid_info(raw: text): Uuid or ValidationError` | Read versions 1 to 8 with the RFC variant. |
| `iso.url_info(raw: text): Url or ValidationError` | Split a basic HTTP or HTTPS address without decoding escapes. |
| `iso.ip_info(raw: text): IpAddress or ValidationError` | Read the network order bytes and address version. |
| `iso.semver_info(raw: text): Version or ValidationError` | Check the numeric core, prerelease identifiers and build metadata. |
| `iso.semver_compare(left: text, right: text): int or ValidationError` | Compare complete versions by precedence, ignoring build metadata. |
| `iso.email(raw: text): text or ValidationError` | Check a simple ASCII mailbox and lowercase its domain. |
| `iso.e164(raw: text): text or ValidationError` | Check a plus sign and 7 to 15 digits starting with a nonzero digit. |
| `iso.country_code(raw: text): text or ValidationError` | Uppercase two ASCII letters without checking assignment. |
| `iso.currency(raw: text): text or ValidationError` | Uppercase three ASCII letters without checking assignment. |
| `iso.countries(): list<Country>` | List assigned countries and territories in alpha-2 order. |
| `iso.country(raw: text): Country or ValidationError` | Look up a country by its two-letter code. |
| `iso.currencies(): list<CurrencyInfo>` | List current currency, fund and special codes in alphabetic order. |
| `iso.currency_info(raw: text): CurrencyInfo or ValidationError` | Look up a code and its optional minor unit count. |
| `iso.country_currencies(raw: text): list<CurrencyPeriod> or ValidationError` | List recorded currency intervals for a country, including historical codes. |
| `iso.iban(raw: text): text or ValidationError` | Validate and normalize an ISO 13616 IBAN using Mod-97 checksum verification. |
| `iso.uuid(raw: text): text or ValidationError` | Check the 8-4-4-4-12 hexadecimal pattern and lowercase the digits. |
| `iso.uuid_v7(): text` | Generate a version 7 UUID with a millisecond timestamp. |
| `iso.uuid_v4(): text` | Generate a version 4 UUID. |
| `iso.url(raw: text): text or ValidationError` | Check a basic HTTP or HTTPS address and reject spaces and control characters. |
| `iso.ip_addr(raw: text): text or ValidationError` | Validate an IPv4 or IPv6 network address. |
| `iso.semver(raw: text): text or ValidationError` | Check three numeric version components before the first hyphen or plus sign. |
| `iso.iso8601_duration_parse(raw: text): record or ValidationError` | Parse an ISO 8601 duration string (e.g. P1Y2M3DT4H5M6S) into structured fields. |
| `iso.iso8601_duration_format(dur: record): text` | Format a structured duration record into canonical ISO 8601 duration text. |
| `iso.iso8601_week_date(year: int, month: int, day: int): text or ValidationError` | Convert a calendar date to ISO 8601 week date format (YYYY-Www-D). |
| `iso.iso8601_ordinal_date(year: int, month: int, day: int): text or ValidationError` | Convert a calendar date to ISO 8601 ordinal date format (YYYY-DDD). |
| `iso.subdivision(raw: text): text or ValidationError` | Validate and canonicalize an ISO 3166-2 country subdivision code. |
| `iso.language(raw: text): record or ValidationError` | Look up an ISO 639 language code and return its alpha-2, alpha-3, and English name. |
| `iso.mod97_compute(input: text): int or ValidationError` | Compute the ISO 7064 Mod 97-10 check digits (01..98) for an alphanumeric payload. |
| `iso.mod97_check(input: text): bool` | Verify an ISO 7064 Mod 97-10 payload including its trailing two check digits. |
| `iso.uuid_v5(namespace_uuid: text, name: text): text or ValidationError` | Compute a deterministic RFC 9562 SHA-1 UUIDv5 from namespace UUID and name. |
| `iso.ulid_new(): text or ValidationError` | Generate a fresh 26-character Crockford Base32 ULID. |
| `iso.ip_canonical(raw: text): text or ValidationError` | Parse and format an IPv4 or RFC 5952 compressed IPv6 address. |
| `iso.cidr_contains(cidr: text, ip: text): bool or ValidationError` | Return true when ip falls inside the IPv4 or IPv6 CIDR block. |
| `iso.semver_satisfies(version: text, range: text): bool or ValidationError` | Check whether a semantic version satisfies a range (^, ~, >=, <=, >, <, =, OR, space-AND). |

Check `is ValidationError` on a fallible result or choose a recovery action with `or`.
An invalid constant or a field read before recovery stops compilation.

| Compiler code | Meaning |
| --- | --- |
| `E002` | Unknown name or private name of another package. |
| `E005` | Wrong type, variance mismatch, or unchecked optional. |
| `E006` | Fallible result used without or or is. |


## Read the clock

A timestamp describes when something happened. Measure a duration with `time.monotonic_ns()` instead.
It never requests network time. Imports, checking, compilation and formatting also work offline.

Save this program as `main.prpl`. First run it without an `[ntp]` section.

```prpl
use `std/time`
let reading = time.sample()
print(reading.source, reading.quality, reading.attempts)
if !reading.synchronized {
    print(`skip this reading`)
} else {
    print(`received network time`)
}
```

With only the host clock available, the program prints these lines.

```text
host local 0
skip this reading
```

To request a sample, add these settings to the project's `pkg.toml`.
Replace the loopback address and port with your server's address and port.
The example uses a local test responder. PRPL does not start a server.

```toml
[capabilities]
net = true

[ntp]
host = "127.0.0.1"
port = 123
deadline_ms = 1000
retries = 1
```

Run the program again. Rebuild standalone executables after changing these settings.
When the server answers the first request with a valid sample, the program prints these lines.

```text
ntp unauthenticated 1
received network time
```

The client reads the host first. Only the configured server receives requests.
The default port is 123. A deadline of 1 to 10,000 milliseconds covers lookup and all attempts.
The defaults are 1,000 milliseconds and zero retries. You can request up to three retries.
The native client runs on supported Unix hosts. The browser reports network time as unavailable.

| Field | How to use it |
| --- | --- |
| `host_ms` | Keep the original reading for comparison. |
| `epoch_ms` | Use the selected time. A failed request preserves the original reading. |
| `source`, `quality` | Check for `host local`, `host fallback` or `ntp unauthenticated`. |
| `synchronized`, `reason` | Reject a fallback when a network sample is required. Inspect the reason on failure. |
| `attempts`, `stratum` | Count requests and read the responding server's distance from its reference clock. |
| `offset_us`, `delay_us` | Read the estimated correction and round-trip delay in microseconds. |
| `uncertainty_us` | Estimate uncertainty from half the delay, root distance and microsecond rounding. |

Use the last three measurements only when `synchronized` is true.
A valid response gives a timing estimate. It cannot establish the server's identity.
No read changes the system clock. `time.utc_now_ms()` and `time.utc_now_ns()` follow the same selection policy.
Use `time.sample()` when you need the source or the reason for a fallback.
