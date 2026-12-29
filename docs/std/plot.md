# `std/plot`

Declarative 2D charts (`plot`, `scatter`, `bar`, `hist`, `imshow`) with SVG and PNG export.

## When to use

Use `std/plot` to render publication-ready charts from PRPL pipelines.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `figure` | `plot.figure(...)` | Standard `std/plot` member `figure`. |
| `subplots` | `plot.subplots(...)` | Standard `std/plot` member `subplots`. |
| `axes` | `plot.axes(...)` | Standard `std/plot` member `axes`. |
| `axis` | `plot.axis(...)` | Standard `std/plot` member `axis`. |
| `xlim` | `plot.xlim(...)` | Standard `std/plot` member `xlim`. |
| `xticks` | `plot.xticks(...)` | Standard `std/plot` member `xticks`. |
| `xlabel` | `plot.xlabel(...)` | Standard `std/plot` member `xlabel`. |
| `ylim` | `plot.ylim(...)` | Standard `std/plot` member `ylim`. |
| `yticks` | `plot.yticks(...)` | Standard `std/plot` member `yticks`. |
| `ylabel` | `plot.ylabel(...)` | Standard `std/plot` member `ylabel`. |
| `title` | `plot.title(...)` | Standard `std/plot` member `title`. |
| `text` | `plot.text(...)` | Standard `std/plot` member `text`. |
| `legend` | `plot.legend(...)` | Standard `std/plot` member `legend`. |
| `tight_layout` | `plot.tight_layout(...)` | Standard `std/plot` member `tight_layout`. |
| `plot` | `plot.plot(...)` | Standard `std/plot` member `plot`. |
| `scatter` | `plot.scatter(...)` | Standard `std/plot` member `scatter`. |
| `bar` | `plot.bar(...)` | Standard `std/plot` member `bar`. |
| `hist` | `plot.hist(...)` | Standard `std/plot` member `hist`. |
| `boxplot` | `plot.boxplot(...)` | Standard `std/plot` member `boxplot`. |
| `imshow` | `plot.imshow(...)` | Standard `std/plot` member `imshow`. |
| `contour` | `plot.contour(...)` | Standard `std/plot` member `contour`. |
| `errorbar` | `plot.errorbar(...)` | Standard `std/plot` member `errorbar`. |
| `fill_between` | `plot.fill_between(...)` | Standard `std/plot` member `fill_between`. |
| `scatter_matrix` | `plot.scatter_matrix(...)` | Standard `std/plot` member `scatter_matrix`. |
| `linear_scale` | `plot.linear_scale(...)` | Standard `std/plot` member `linear_scale`. |
| `log_scale` | `plot.log_scale(...)` | Standard `std/plot` member `log_scale`. |
| `colorbar` | `plot.colorbar(...)` | Standard `std/plot` member `colorbar`. |
| `save_svg` | `plot.save_svg(...)` | Standard `std/plot` member `save_svg`. |
| `save_png` | `plot.save_png(...)` | Standard `std/plot` member `save_png`. |
| `show` | `plot.show(...)` | Standard `std/plot` member `show`. |

## Errors, faults, and complexity

- **Errors and faults:** Mismatched series lengths or invalid file paths return `ValidationError` or `IoError`.
- **Complexity:** Rendering scales linearly with the number of plotted points.

## Runnable example

```prpl
use `std/plot`
let canvas = plot.figure(8.0, 4.0, 100, `#ffffff`)
let panels = plot.subplots(canvas, 1, 1)
let ax = plot.axes(panels, 0)
let _ = plot.xlim(ax, 0.0, 4.0)
assert(true, `builds figure and axis bounds`)
print(`plot_ok`)
```

Back to [Standard Library Index](index.md).
