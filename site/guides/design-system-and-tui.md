# TUI and Unified Design System Guide

PRPL drives terminal UIs (TUIs), browser WebAssembly views, and documentation sites from one shared DTCG token system.
Use [`std/ui`](../std/ui.md) and `assets/ui/` so colors, spacing, contrast, and motion stay consistent across every surface.

## Why one unified design system

Hardcoding raw ANSI escape sequences, inline `<style>` tags, or `#hex` colors creates drift across apps.
PRPL enforces one source of truth:

1. **DTCG tokens (`brand.tokens.json` / `assets/ui/`):** Define palette primitives, semantic roles, spacing, typography, and motion curves once.
2. **Typed `std/ui` runtime:** Load tokens, resolve semantic roles, emit CSS custom properties, and style terminal text safely.
3. **Shared state reducer:** Write one pure PRPL state machine and render it to both ANSI terminals and browser DOM/WASM.

## Core `std/ui` APIs

Import ``use `std/ui` `` (no special capabilities needed):

| Function | Purpose |
| :--- | :--- |
| `ui.tokens_load(raw_json)` | Parse a DTCG token JSON document into a validated token map |
| `ui.tokens_resolve(tokens, path)` | Resolve a semantic role reference such as `role.accent.dark` |
| `ui.tokens_css_vars(tokens)` | Emit `:root { --token: value; }` CSS variables for web views |
| `ui.ansi_style(label, style)` | Wrap terminal text with clean ANSI color or emphasis codes |
| `ui.strip_ansi(styled)` | Strip ANSI escape codes for plain-text logs and golden test assertions |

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

## Build a thermostat with two views

Open the [climate controller](../design-system.html). Raise the temperature to 22 °C.
The slider moves and the terminal bar grows by one block.
Both views get the new temperature from [the PRPL program](../examples/design_tokens_tui/main.prpl).

### Cancel a reset

1. Focus **Control** and press the right arrow to open **Settings**.
2. Enable **Eco mode** with Space. Move to **Heat** with the arrow keys.
3. Enter `31` and press Enter. The field keeps focus and explains the valid range.
4. Enter `22` and press Enter. Open **Reset** and press Escape.
5. Check that the terminal still shows 22 °C on **Control**. Settings retains Eco and Heat.
6. Open **Reset** again. Choose **Confirm reset** to return to 21 °C, Auto and Eco off.

The example changes only its own state. It has no connection to a heating system.

### Replay the same choices in the terminal

Run these commands from the PRPL checkout. Each invocation starts at 21 °C and prints the final frame.

```bash
prpl run --vm examples/design_tokens_tui/main.prpl -- --terminal + settings eco heat reset cancel control
prpl run --vm examples/design_tokens_tui/main.prpl -- --terminal + settings eco heat reset confirm
```

The first frame shows `22 °C`, a filled circle and `heat`. The second shows `21 °C`, an empty circle and `auto`.
Omit the last word to inspect the preceding screen.

Follow `action` in the program. It turns a key such as `+` into the intent `Intent.Increment`.
The function `climate_step` applies that change and clamps the temperature.
During reset it accepts only cancellation or confirmation.
The browser passes each action to the same program in WebAssembly and updates existing controls to preserve focus.

## Themes, contrast, locales, and motion

Choose **Light theme** and then **More contrast**. The text changes to black in both views.
Choose **Български** to check how longer labels fit. Change **Motion** to **Off** to skip movement.

The [token source](../examples/design_tokens_tui/brand.tokens.json) defines colors, sizes, spacing and durations.
A role connects a purpose to a color. For example, `role.accent.dark` points to `color.accent.dark`.
Edit that reference to `{color.blue.dark}` to try the blue accent.
Run the generator again after restoring your choice.

```bash
python3 scripts/design_tokens.py --write
python3 scripts/design_tokens.py
```

The first command updates the PRPL palette and editor stylesheet.
The second checks for stale output. The site builder reads the same roles for documentation and benchmarks.

## Keep all showcase apps unified

Apply the same token contract across every PRPL TUI and web app (`examples/design_tokens_tui/`, `examples/prpl_task/`, `examples/prpl_lsd/`):

- Never hardcode `#hex` colors or inline CSS rules inside `.prpl` source files.
- Resolve semantic roles (`accent`, `surface`, `danger`, `muted`) from `assets/ui/` tokens.
- Use `ui.strip_ansi(...)` in `@unit` tests so terminal layout assertions stay portable across CI runners.

## Source previews and formal limits

Choose **Desktop** under **Source previews**. Move the slider and find the new value in `target-c`.
The mobile samples use the selected surface color. The MCU snippet packs red, green and blue into 5, 6 and 5 bits.
The motion table stores every second sample as an integer. Divide a value by 16384 to recover its approximate position.

Run the full test, Z3 proof, and benchmark suite for the design system:

```bash
prpl test examples/design_tokens_tui/main.prpl
prpl prove examples/design_tokens_tui/main.prpl
python3 examples/design_tokens_tui/bench_design_system.py
```

The tests compare each channel with integer rounding.
Z3 checks the packed RGB565 range and all three extracted channels for every 8-bit RGB input.
It also checks the temperature clamp for inputs from −50 to 120 °C.

The [benchmark](../benchmarks.html?suite=design_tokens_tui) times native process startup, terminal output and source generation together.
See also [Chapter 1: Install and Hello World](../language/01-hello-and-install.md) and [`std/ui`](../std/ui.md).
