# Design System and TUI Guide

PRPL drives terminal UIs (TUIs), browser WebAssembly views, and dashboards from one shared W3C DTCG token system.
Use [`std/ui`](../std/ui.md) and `assets/ui/tokens.json` so colors, contrast, spacing, and motion stay identical everywhere.

## Shared W3C DTCG token assets

Hardcoding raw ANSI escape sequences, inline `<style>` tags, or `#hex` colors creates visual drift across apps.
PRPL stores one canonical token set under `assets/ui/`:

- `assets/ui/tokens.json` — W3C DTCG palette primitives, semantic roles (`accent`, `surface`, `danger`, `muted`), spacing, and motion curves.
- `assets/ui/ui.toml` — Default theme (`dark`), contrast mode (`standard`), and refresh cadence.
- `assets/ui/dashboard.css` and `assets/ui/shell.html` — Shared web dashboard shell generated from the same token roles.

## Core `std/ui` APIs

Import ``use `std/ui` `` (no special capabilities needed):

| Function | Purpose |
| :--- | :--- |
| `ui.tokens_load(raw_json)` | Parse a DTCG token JSON document into a validated token map |
| `ui.tokens_resolve(tokens, path)` | Resolve a semantic role reference such as `role.accent.dark` |
| `ui.tokens_css_vars(tokens)` | Emit `:root { --token: value; }` CSS variables for web views |
| `ui.ansi_style(label, style)` | Wrap terminal text with clean ANSI color or emphasis codes |
| `ui.strip_ansi(styled)` | Strip ANSI escape codes for plain-text logs and golden test assertions |
| `ui.term_width()` / `ui.term_height()` | Query terminal dimensions without OS-specific shell spawns |

## Quick runnable TUI styling example

Test terminal styling and plain-text stripping deterministically with `assert(...)`:

```prpl
use `std/ui`

fn status_badge(label: text, ok: bool): text {
    let color = ok ? `green` : `red`
    return ui.ansi_style(`[{label}]`, color)
}

@unit
test `TUI status badges style and strip cleanly` {
    let pass_badge = status_badge(`PASS`, true)
    let fail_badge = status_badge(`FAIL`, false)
    assert(ui.strip_ansi(pass_badge) == `[PASS]`, `strips ANSI cleanly for logs`)
    assert(ui.strip_ansi(fail_badge) == `[FAIL]`, `preserves plain text label`)
    print(pass_badge, fail_badge)
}
```

## Formally verified design system (`examples/prpl_design/`)

PRPL verifies accessibility, keyboard navigation, and responsive layout mathematically with vendored Z3 in `examples/prpl_design/`.

- **`contrast.prpl` (WCAG 2.1 AA / AAA):** Models relative luminance in fixed-point integers (`0..10000`). Proves `wcag_aa` (`4.5:1`) and `wcag_aaa` (`7.0:1`) contrast thresholds hold across light, dark, and high-contrast themes.
- **`focus.prpl` (D-pad and keyboard focus graph):** Models focus transitions across `Nav`, `Hero`, `PrimaryCta`, and `Footer`. Proves every interactive node is reachable with zero focus traps.
- **`layout.prpl` (Safe-area layout solver):** Computes `safe_inset`, `content_width`, and `content_height` for Mobile (`16px`), Desktop (`24px`), and TV (`48px`) viewports. Proves zero out-of-safe-area overflow across all viewport intervals.
- **`emit.prpl` and `main.prpl`:** Emits verified `tokens.json`, `layout.json`, and `focus_graph.json` artifacts directly from the proved model.

Run tests and discharge every Z3 proof obligation:

```bash
prpl test examples/prpl_design/
prpl prove examples/prpl_design/
prpl run --vm examples/prpl_design/main.prpl
```

## Live animated captures across four targets

These animated WebP recordings show real PRPL execution across Linux desktop, Android 15, Browser WASM, and Linux TUI.

### Native Linux Desktop (`desktop-native-linux.webp`)

![PRPL-native Linux desktop app compiled with prpl build --shared running std/ui tokens and Z3-proved layout](../assets/design-system/desktop-native-linux.webp)

*Compiled `libprpl_app_desktop.so` runs on Linux X11 (`DISPLAY=:0`) using `std/ui` tokens, Z3 proofs, and checked C-ABI calls.*

### Native Android 15 APK (`mobile-native-android.webp`)

![PRPL-native Android 15 APK running x86_64-linux-android35 NativeActivity on Pixel 6 emulator with live taps](../assets/design-system/mobile-native-android.webp)

*Signed Android 15 APK (`dev.prpl.design`) runs PRPL-compiled `libprpl_android.so` on `Pixel_6_API_35` with live touch input.*

### Browser WebAssembly IDE (`web-wasm-app.webp`)

![PRPL Browser IDE running Rust Tier-0 WASM VM and interactive Tour of PRPL live in Chrome](../assets/design-system/web-wasm-app.webp)

*Browser IDE (`site/ide/`) executes PRPL programs and Tour chapters live inside the compiled Rust WebAssembly runtime.*

### Titan CLI TUI (`tui-titan-cli.webp`)

![Real Linux gnome-terminal running the interactive PRPL Titan CLI TUI with slash commands and side panel](../assets/design-system/tui-titan-cli.webp)

*Real `gnome-terminal` on `DISPLAY=:0` runs the compiled `examples/titan_cli/` TUI with live `/help`, `Tab`, `/config`, and `/mode` commands.*

## Unified TUI components across showcase apps

Three production PRPL CLI tools share `assets/ui/` DTCG tokens and `std/ui` primitives:

| Showcase app | Shared UI components | Verification command |
| :--- | :--- | :--- |
| `examples/prpl_task/` | Embedded `--ui FILE` DTCG HTML dashboard, live parallel `[task]` log prefixes, pass/fail badges | `prpl test examples/prpl_task/` |
| `examples/prpl_lsd/` | Semantic file-type color roles, aligned permission/size columns, tree connectors | `prpl test examples/prpl_lsd/` |
| `examples/titan_cli/` | T3-Code-inspired TUI with unified diffs, collapsible tool cards, status bar, bracketed paste | `prpl test examples/titan_cli/` |

Follow three rules when building new PRPL TUI or web tools:

1. Never hardcode `#hex` colors or inline CSS rules inside `.prpl` source files.
2. Resolve semantic roles (`accent`, `surface`, `danger`, `muted`) from `assets/ui/tokens.json`.
3. Use `ui.strip_ansi(...)` in `@unit` tests so layout assertions stay portable across CI runners.

## Build a thermostat with two views

Open the [climate controller](../design-system.html) and raise the temperature to 22 °C.
The slider moves and the terminal bar grows by one block.
Both views execute the exact same reducer in [the PRPL program](../examples/design_tokens_tui/main.prpl).

Replay the same key sequence in your terminal:

```bash
prpl run --vm examples/design_tokens_tui/main.prpl -- --terminal + settings eco heat reset cancel control
prpl run --vm examples/design_tokens_tui/main.prpl -- --terminal + settings eco heat reset confirm
```

The first frame shows `22 °C`, a filled circle, and `heat`.
The second confirms the reset and returns to `21 °C`, an empty circle, and `auto`.

## Themes, contrast, locales, and token sync

Edit `examples/design_tokens_tui/brand.tokens.json` to try alternate accent or contrast roles.
Regenerate the shared palette and verify zero drift:

```bash
python3 scripts/design_tokens.py --write
python3 scripts/design_tokens.py
```

Run the thermostat tests, Z3 RGB565 proofs, and startup benchmark:

```bash
prpl test examples/design_tokens_tui/main.prpl
prpl prove examples/design_tokens_tui/main.prpl
python3 examples/design_tokens_tui/bench_design_system.py
```

Compare the startup measurements in the [design-tokens benchmark suite](../benchmarks.html?suite=design_tokens_tui).

See also [Chapter 1: Install and Hello World](../language/01-hello-and-install.md) and [`std/ui`](../std/ui.md).
