# PRPL Formally Verified Design System

This package proves WCAG 2.1 contrast, D-pad focus reachability, and safe-area layout bounds with Z3.
It emits verified `tokens.json`, `layout.json`, and `focus_graph.json` payloads from one model.

## Run tests and proofs

```bash
prpl test examples/prpl_design/
prpl prove examples/prpl_design/
prpl run examples/prpl_design/main.prpl
```

## Regenerate screenshots

```bash
python3 -B scripts/render_design_screenshots.py
```

## Form-factor renders

### Desktop OS (1440×900)

![PRPL Design System Desktop OS dashboard showing DTCG tokens, WCAG AAA/AA contrast badges, and Z3 proofs](../../docs/assets/design-system/desktop-os.png)

*Desktop OS dashboard using 24px safe insets (`1392px` content width) and verified DTCG roles.*

### Mobile iOS and Android (390×844)

![PRPL Design System Mobile viewport at 390x844 showing 16px safe-area guides, responsive cards, and bottom tab bar](../../docs/assets/design-system/mobile-ios-android.png)

*Mobile viewport using 16px safe insets (`358px` content width) with notch and home-indicator guides.*

### TUI Terminal (1280×760)

![PRPL Design System TUI terminal view at 1280x760 rendering prpl-task and titan_cli ANSI layouts](../../docs/assets/design-system/tui-terminal.png)

*Terminal view rendering `prpl-task` and `titan_cli` layouts from shared `assets/ui/tokens.json` roles.*

### TV 10-Foot Interface (1920×1080)

![PRPL Design System 10-foot TV interface at 1920x1080 showing a 48px overscan safe-area frame and D-pad focus ring](../../docs/assets/design-system/tv-10ft-focus.png)

*10-foot TV interface using 48px overscan insets (`1824px` content width) and the verified focus graph.*
