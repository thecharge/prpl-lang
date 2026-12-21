# PRPL Design System, Day-0 Kit, and TUI Guide

PRPL treats visual design, motion, interaction, and accessibility as one typed contract.
One DTCG 2025.10 token source drives TUI, Web, Desktop, Mobile, Embedded, and GPU targets.

Open the live interactive playground on [Design System & TUI Lab](../design-system.html).

## Four Contracts in One Pipeline

| Contract | Source | Checked For |
| :--- | :--- | :--- |
| Visual | DTCG 2025.10 JSON (`*.tokens.json`, `*.resolver.json`) | WCAG 2.2 AA/AAA contrast, Porter-Duff alpha, gamut, RGB565 drift |
| Motion | DTCG durations + typed PRPL springs | Spring stability, reduced-motion policy, WCAG 2.3.1 flash safety (`<= 3 Hz`) |
| Interaction | Typed PRPL state machines and intents | Keyboard reachability, zero keyboard traps, pointer cancellation |
| Accessibility | Typed `Semantics` records (`role`, `name`, `live`) | Non-empty names per locale, valid role states, closed-functionality prompts |

## Day-0 Kit Summary

The Day-0 Kit ships ready for production with zero waivers:

- **53 DTCG tokens + 3 springs:** surfaces, content, actions, status, borders, focus rings, spacing, radii, typography, and `spatial_default` / `spatial_fast` / `effects_default`.
- **19 components on 10 state machines:** Screen, Stack, Scroll, Text, Icon, Button, Link, Checkbox, Switch, RadioGroup, and Tabs. It also includes Slider, TextField, Select, Disclosure, Dialog, Tooltip/Toggletip, Notice, and Progress.
- **2 locales:** English (`en`) and Bulgarian (`bg` Cyrillic) to test glyph coverage and text growth.
- **5 target paths + TUI + GPU/CPU fallback:**
  - **TUI:** Live terminal dashboard with ANSI colors, contrast badges, and keyboard intents.
  - **Web:** Semantic HTML, `@layer tokens`, `light-dark()`, `forced-colors`, and CSS `linear()` springs.
  - **Desktop:** Slint `.slint` output with lazy AccessKit semantics.
  - **Mobile:** SwiftUI and Android Jetpack Compose bindings with native springs.
  - **Embedded:** Freestanding C11 LVGL `const` RGB565 + `Q2.14` flash tables (0 RAM) plus a 128-byte page renderer for CH32V003 1-bit displays.
  - **GPU / CPU fallback:** WGSL compute compositing with bit-identical CPU fallback.

## Reference App: Smart Climate Controller

The full runnable package lives in [examples/design_tokens_tui/main.prpl](../examples/design_tokens_tui/main.prpl).
It models all three reference screens from one typed PRPL source:

1. **Control screen:** Target temperature slider (`16..30 °C`), eco-mode switch, Heat/Cool/Auto radio group, sync button, and progress bar.
2. **Settings screen:** General/Network/Alerts tabs, advanced disclosure, Wi-Fi select, masked secret password, and email alert field.
3. **Reset screen:** Consequential factory-reset confirmation dialog (`alertdialog`) and polite/assertive status notice.

## Live Verified Screenshots

Headless Chrome renders both interactive pages directly from PRPL inside WebAssembly with zero console errors.

![Live btop TrueColor TUI and multi-target Design System Studio running in PRPL WASM](../assets/design-system-tui-live.png)

![Live PRPL Pulse Monitor and Benchmark Lab running in PRPL WASM](../assets/pulse-live-wasm.png)

## Keyboard Shortcuts and Accessibility

Both studios support full keyboard control, `aria-pressed` states, and polite live regions:

| Page | Keys | Action |
| :--- | :--- | :--- |
| Design System | `1`–`5` | Switch target (`TUI`, `Web`, `Desktop`, `LVGL`, `CH32V003`) |
| Design System | `+` / `-`, `e`, `m` | Adjust target temperature, toggle Eco mode, cycle HVAC mode |
| Design System | `t`, `c`, `l` | Toggle dark/light theme, high contrast, and EN/BG locale |
| PRPL Pulse | `1`–`6`, `Space`, `r`, `l` | Switch target (`T1`–`T6`), pause monitor, open lab, switch locale |

## Run, Test, and Prove Locally

```bash
prpl prove examples/design_tokens_tui/main.prpl
prpl test examples/design_tokens_tui/main.prpl
prpl run examples/design_tokens_tui/main.prpl
python3 examples/design_tokens_tui/bench_design_system.py
```

Verified Z3 SMT proof output from `prpl prove`:

```text
PROVED RGB565 quantization always fits in 16 bits for every 8-bit channel: 1 obligation(s)
PROVED climate target temperature slider always stays inside 16..30 C: 1 obligation(s)
PROVED positive stiffness, damping, and mass guarantee a stable spring: 1 obligation(s)
PROVED WCAG 2.3.1 rejects any animation above 3 flashes per second: 1 obligation(s)
4 proved, 0 not proved

PROVED MET-2 efficiency inherits the weakest source provenance label: 2 obligation(s)
PROVED LAB-2 checksum mismatch always fails backend agreement: 1 obligation(s)
PROVED MET-5 sampling rate stays strictly inside 0.2 to 10.0 Hz: 1 obligation(s)
3 proved, 0 not proved
```
