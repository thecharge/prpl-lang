# Built-Ins & Standard Library Reference

PRPL ships with zero-overhead built-in functions, rich core type methods, and 23 `std/*` modules.

```mermaid
flowchart LR
  Core["Core Built-ins & Type Methods"] --> Pure["Pure std/* Modules (Zero Effects)"]
  Core --> Eff["Effect std/* Modules (Capability Checked)"]
  Pure --> Meta["std/meta, std/text, std/bits, std/stats, std/json"]
  Eff --> Sys["std/fs, std/regex, std/mem, std/http, std/db, std/os, std/gpu"]
```

## Core Built-In Functions

Call these functions in any PRPL file without an import.

| Built-In | Purpose |
| --- | --- |
| `print(x, ...)` | Writes formatted values to stdout |
| `len(x)` / `byte_len(s)` | Returns element count or exact UTF-8 byte length |
| `assert(cond, msg)` | Traps with `F001` when `cond` is false |
| `div(a, b)` | Checked integer division (traps `F004` on zero) |
| `int(x)` / `float(x)` / `text(x)` | Converts values to core scalar types |
| `abs(x)` / `min(a, b)` / `max(a, b)` / `sqrt(x)` | Numeric helpers |
| `sum(xs)` / `sort(xs)` / `matmul(a, b)` | Deterministic list and matrix operations |
| `read(path)` / `write(path, s)` | Reads or writes files (`fs_read` / `fs_write`) |
| `read_lines(path)` / `read_chunks(path, n)` | Streams files in bounded memory |
| `now_ns()` / `env(name)` | Monotonic clock and safe environment lookup |
| `any()` / `crc32(init, bytes)` | Property-test generator and IEEE CRC32 |

## Core Properties & Methods

- `text`: properties `.len`, `.byte_len`, `.is_empty`; methods `.trim()`, `.upper()`, `.lower()`, `.contains(s)`, `.starts_with(s)`, `.ends_with(s)`, `.split(sep)`, `.replace(a, b)`, `.chars()`, `.lines()`, `.chunks(n)`.
- `list<T>`: properties `.len`, `.is_empty`, `.first`, `.last`; methods `.push(v)`, `.map(f)`, `.filter(f)`, `.reduce(init, f)`, `.sum()`, `.contains(v)`, `.join(sep)`, `.take(n)`, `.slice(a, b)`, plus `xs[1..=3]` and `xs[-1]`.
- `int` / `float`: properties `.abs`, `.floor`, `.ceil`, `.round`; methods `.min(b)`, `.max(b)`, `.clamp(lo, hi)`.
- `record`: properties `.keys`, `.values`; destructuring (`let { a, b: { c } } = obj`) and spread (`{ ...obj, k: v }`).

## All 23 `std/*` Modules

Import modules with `use "std/<name>"`.

| Module | Kind | Key Functions |
| --- | --- | --- |
| `std/meta` | Pure | `meta.version()`, `meta.author()`, `meta.about()`, `meta.license()` |
| `std/text` | Pure | `text.trim`, `text.upper`, `text.lower`, `text.replace`, `text.split`, `text.join` |
| `std/bits` | Pure | `bits.and`, `bits.or`, `bits.xor`, `bits.shl`, `bits.shr`, `bits.wrap_add`, `bits.add_carry` |
| `std/stats` | Pure | `stats.mean`, `stats.median`, `stats.variance`, `stats.stddev` |
| `std/json` | Pure | `json.parse`, `json.format` |
| `std/csv` | Pure | `csv.parse` |
| `std/html` | Pure | `html.escape` |
| `std/buf` | Pure | Fixed-capacity byte buffers for zero-GC protocols |
| `std/map` / `std/set` | Pure | Deterministic insertion-ordered maps and sets |
| `std/once` | Pure | One-time deterministic initialization |
| `std/queue` | Stateful | `queue.ring(cap)`, `queue.push`, `queue.pop`, `queue.items`, `queue.len` |
| `std/board` | Stateful | `board.open()`, `board.put`, `board.get`, `board.get_or_make` |
| `std/pool` | Effect | Bounded worker pool helpers |
| `std/fs` | Effect (`fs:read`) | `fs.exists`, `fs.is_dir`, `fs.is_file`, `fs.file_size`, `fs.walk` |
| `std/regex` | Effect (`fs:read`) | `regex.is_match`, `regex.is_match_i`, `regex.find_all`, `regex.search_file` |
| `std/mem` | Effect (`mem`) | `mem.limit(14<MB>) { ... }`, `mem.used()`, `mem.peak()`, `mem.rss_bytes()` |
| `std/http` | Effect (`net`) | `http.get(url)` (taint-tracked, mockable in unit tests) |
| `std/db` | Effect (`fs:write`) | `db.query_with(sql, params)` (rejects tainted SQL strings) |
| `std/os` | Effect (`proc`) | `os.run` (safe argument array execution) |
| `std/gpu` | Effect (`gpu`) | `gpu.run` (multi-kernel `@gpu` dispatch) |
| `std/testing` | Test | `testing.mock`, `testing.mock_down`, `testing.tempdir`, `testing.snapshot`, `testing.run` |
| `std/probe` | Effect | `probe.steps()`, `probe.bytes()` |
