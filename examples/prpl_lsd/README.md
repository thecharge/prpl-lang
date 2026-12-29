# prpl-lsd

A full 1:1 parity port of [`stolinski/blsd`](https://github.com/stolinski/blsd) (Blood's `lsd` directory listing tool) written in strict, idiomatic **PRPL Level 3**.

## Features (1:1 `blsd` Parity)

- **Layouts:** Supports `--grid` (`-w`/`--width`, `COLUMNS`), `-1`/`--oneline`, `-l`/`--long` (`--header`), `--tree` (`--depth`, `--max-shown`), `-R`/`--recursive`, and `--json`.
- **Filtering & Traversal:** `-a`/`--all`, `-A`/`--almost-all`, `-d`/`--directory-only`, `-I`/`--ignore-glob`, `--tree-filter`, `--gitignore`, `-L`/`--dereference`, `-H`/`--dereference-command-line`, and `mem.limit(32<MB>)` bounded execution.
- **Sorting:** `--sort name|Name|size|time|version|extension|Extension|git|git-status|none`, `-S`, `-t`, `-X`, `-v`, `-G`, `-U`, `-f`, `-r`/`--reverse`, `--group-directories-first`, `--group-dirs none|first|last`, and `--ftime mtime|atime|ctime|btime`.
- **Icons & Colors:** Supports Nerd Font (`--icon-theme fancy`), Unicode (`--icon-theme unicode`), ANSI 256-color (`LS_COLORS`, `NO_COLOR`), `--classic`, `--no-symlink`, `-N`, and indicators (`-F`/`-p`).
- **Columns & Metadata:** Configures `--size`, `--permission`, `--date`, `--blocks`, `-i`, `-n`, `-s`, `-g`/`--git`, `--generate-config`, `--version`, and `--help`.

## Architecture

| Module | Responsibility |
| --- | --- |
| `types.prpl` | Strict Level 3 `enum` unions (`SortBy`, `GroupDirs`, `ColorMode`, `IconMode`, `LayoutMode`, `EntryKind`, `BlockKind`) and typed records (`FileEntry`, `CliConfig`, `ThemeStyle`). |
| `cli.prpl` | Complete 1:1 `blsd` flag parser, short-flag cluster expansion, option resolver, `--help`, and `--generate-config`. |
| `icons.prpl` | Typed Nerd Font (`Fancy`) and Unicode (`Unicode`) icon tables by directory name, filename, extension, prefix, and kind. |
| `colors.prpl` | ANSI 256-color theme, `LS_COLORS` matcher, control-character sanitization, GNU shell quoting, and ANSI-stripped cell width. |
| `sort.prpl` | Deterministic `O(N log N)` merge sort across all 9 sort keys and glob matcher (`*`, `**`, `?`, `[a-z]`). |
| `scanner.prpl` | Single-invocation directory stat scanner, `.gitignore` rule loader, symlink target/broken check, and lazy `git status` annotator. |
| `render.prpl` | Aligned column width measurement, size/permission/date formatters, grid/table/tree/recursive/JSON renderers. |
| `main.prpl` | `mem.limit(32<MB>)` entrypoint with `@span` OpenTelemetry instrumentation. |
| `lsd_test.prpl` | `@unit`, `@integration`, and `@e2e` test suite verified identically across VM and C11. |

## Build & Verify

```bash
prpl check --level 3 examples/prpl_lsd/main.prpl
prpl test --level 3 examples/prpl_lsd/lsd_test.prpl
prpl test --vm --level 3 examples/prpl_lsd/lsd_test.prpl
prpl build --level 3 --backend c11 --optimize examples/prpl_lsd/main.prpl -o target/bin/prpl-lsd
```
