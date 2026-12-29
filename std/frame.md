# `std/frame`

Typed columnar DataFrames with null masks, joins, groupby, rolling windows, CSV, and Parquet.

## When to use

Use `std/frame` for tabular analytics, resampling, and Parquet archives.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `group_fixed` | `frame.group_fixed(...)` | Standard `std/frame` member `group_fixed`. |
| `read_parquet` | `frame.read_parquet(...)` | Standard `std/frame` member `read_parquet`. |
| `to_parquet` | `frame.to_parquet(...)` | Standard `std/frame` member `to_parquet`. |
| `rolling` | `frame.rolling(...)` | Standard `std/frame` member `rolling`. |
| `describe` | `frame.describe(...)` | Standard `std/frame` member `describe`. |
| `resample` | `frame.resample(...)` | Standard `std/frame` member `resample`. |
| `pivot_table` | `frame.pivot_table(...)` | Standard `std/frame` member `pivot_table`. |
| `melt` | `frame.melt(...)` | Standard `std/frame` member `melt`. |
| `apply` | `frame.apply(...)` | Standard `std/frame` member `apply`. |
| `astype` | `frame.astype(...)` | Standard `std/frame` member `astype`. |
| `read_csv` | `frame.read_csv(...)` | Standard `std/frame` member `read_csv`. |
| `to_csv` | `frame.to_csv(...)` | Standard `std/frame` member `to_csv`. |
| `join` | `frame.join(...)` | Standard `std/frame` member `join`. |
| `merge` | `frame.merge(...)` | Standard `std/frame` member `merge`. |
| `groupby` | `frame.groupby(...)` | Standard `std/frame` member `groupby`. |
| `agg` | `frame.agg(...)` | Standard `std/frame` member `agg`. |
| `sum` | `frame.sum(...)` | Standard `std/frame` member `sum`. |
| `mean` | `frame.mean(...)` | Standard `std/frame` member `mean`. |
| `min` | `frame.min(...)` | Standard `std/frame` member `min`. |
| `max` | `frame.max(...)` | Standard `std/frame` member `max`. |
| `count` | `frame.count(...)` | Standard `std/frame` member `count`. |
| `positions` | `frame.positions(...)` | Standard `std/frame` member `positions`. |
| `unique` | `frame.unique(...)` | Standard `std/frame` member `unique`. |
| `value_counts` | `frame.value_counts(...)` | Standard `std/frame` member `value_counts`. |
| `sort_values` | `frame.sort_values(...)` | Standard `std/frame` member `sort_values`. |
| `drop_duplicates` | `frame.drop_duplicates(...)` | Standard `std/frame` member `drop_duplicates`. |
| `concat` | `frame.concat(...)` | Standard `std/frame` member `concat`. |
| `Index` | `frame.Index(...)` | Standard `std/frame` member `Index`. |
| `Categorical` | `frame.Categorical(...)` | Standard `std/frame` member `Categorical`. |
| `column` | `frame.column(...)` | Standard `std/frame` member `column`. |
| `new` | `frame.new(...)` | Standard `std/frame` member `new`. |
| `values` | `frame.values(...)` | Standard `std/frame` member `values`. |
| `isna` | `frame.isna(...)` | Standard `std/frame` member `isna`. |
| `head` | `frame.head(...)` | Standard `std/frame` member `head`. |
| `tail` | `frame.tail(...)` | Standard `std/frame` member `tail`. |
| `iloc` | `frame.iloc(...)` | Standard `std/frame` member `iloc`. |
| `loc` | `frame.loc(...)` | Standard `std/frame` member `loc`. |
| `filter` | `frame.filter(...)` | Standard `std/frame` member `filter`. |
| `select` | `frame.select(...)` | Standard `std/frame` member `select`. |
| `drop` | `frame.drop(...)` | Standard `std/frame` member `drop`. |
| `rename` | `frame.rename(...)` | Standard `std/frame` member `rename`. |
| `assign` | `frame.assign(...)` | Standard `std/frame` member `assign`. |
| `reset_index` | `frame.reset_index(...)` | Standard `std/frame` member `reset_index`. |
| `copy` | `frame.copy(...)` | Standard `std/frame` member `copy`. |
| `dropna` | `frame.dropna(...)` | Standard `std/frame` member `dropna`. |
| `fillna` | `frame.fillna(...)` | Standard `std/frame` member `fillna`. |
| `replace` | `frame.replace(...)` | Standard `std/frame` member `replace`. |

## Errors, faults, and complexity

- **Errors and faults:** Unknown column names or length mismatches return `ValidationError`.
- **Complexity:** Column projections are `O(1)`; groupby, joins, and sorts run in `O(n log n)`.

## Runnable example

```prpl
use `std/frame` as df
let idx = df.Index([`a`, `b`])
let col = df.column(`v`, `i64`, [10, 20], [true, true])
let tbl = df.new(idx, [`v`], [col])
assert(tbl.rows == 2 && df.values(tbl, `v`) == [10, 20], `DataFrame stores typed column`)
print(tbl.rows)
```

Back to [Standard Library Index](index.md).
