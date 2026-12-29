# `std/stats`

Descriptive statistics, normal CDF, z-scores, Pearson correlation, t-tests, and linear regression.

## When to use

Use `std/stats` for metrics summaries, correlation checks, and regression models.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | `mean`, `median`, `variance`, `stddev` |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `mean` | `stats.mean(...)` | Standard `std/stats` member `mean`. |
| `median` | `stats.median(...)` | Standard `std/stats` member `median`. |
| `variance` | `stats.variance(...)` | Standard `std/stats` member `variance`. |
| `stddev` | `stats.stddev(...)` | Standard `std/stats` member `stddev`. |
| `normal_cdf` | `stats.normal_cdf(...)` | Standard `std/stats` member `normal_cdf`. |
| `zscore` | `stats.zscore(...)` | Standard `std/stats` member `zscore`. |
| `pearsonr` | `stats.pearsonr(...)` | Standard `std/stats` member `pearsonr`. |
| `ttest_ind` | `stats.ttest_ind(...)` | Standard `std/stats` member `ttest_ind`. |
| `linregress` | `stats.linregress(...)` | Standard `std/stats` member `linregress`. |

## Errors, faults, and complexity

- **Errors and faults:** Empty series or insufficient samples return `ValidationError`.
- **Complexity:** Most estimators run in `O(n)` time. `median` runs in `O(n log n)`.

## Runnable example

```prpl
use `std/stats`
let xs = [10.0, 20.0, 30.0]
assert(stats.mean(xs) == 20.0 && stats.median(xs) == 20.0, `mean and median equal 20`)
print(stats.mean(xs), stats.median(xs))
```

Back to [Standard Library Index](index.md).
