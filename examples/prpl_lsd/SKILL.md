---
name: prpl-lsd
description: List directories with icons, ANSI colors, long tables, trees, git status, and JSON via prpl-lsd.
---

# prpl-lsd (Standalone Directory Listing CLI)

`prpl-lsd` (`examples/prpl_lsd/`) is a 1:1 parity port of `stolinski/blsd` in PRPL Level 3.
It uses `mem.limit(32<MB>)` memory bounds and `@span` OpenTelemetry tracing.

## Common Invocations

- `prpl-lsd -la [PATH]` — Long table listing with hidden entries, permissions, sizes, and timestamps.
- `prpl-lsd --tree --depth 2 [PATH]` — Box-drawing directory tree with bounded depth.
- `prpl-lsd --grid -w 100 --icon always --icon-theme unicode [PATH]` — Multi-column grid with Unicode icons.
- `prpl-lsd -lS --group-directories-first [PATH]` — Size-sorted long listing with directories grouped first.
- `prpl-lsd --json [PATH]` — Clean ANSI-free JSON array output for scripts and agents.
- `prpl-lsd -lg --sort git [PATH]` — Long listing annotated with lazy Git index and worktree status.
- `prpl-lsd --classic -l [PATH]` — Classic `ls`-compatible output (no color, no icons, byte sizes, `->` arrows).

## Build and Verify

```bash
prpl check --level 3 examples/prpl_lsd/main.prpl
prpl test --level 3 examples/prpl_lsd/lsd_test.prpl
prpl build --level 3 --backend c11 --optimize examples/prpl_lsd/main.prpl -o target/bin/prpl-lsd
```
