---
name: prpl-design-ui
description: Author PRPL dashboards and UI views using assets/ui DTCG tokens and typed UiNode primitives.
---

# PRPL Design System and Typed UI

Load design tokens, CSS, and HTML shells from `assets/ui/` and `pkg.toml`.
Never embed raw `<style>` blocks, HTML documents, or `#hex` colors in `.prpl` files.

## Configuration in `pkg.toml` (`[ui]`)

- `assets_dir = "assets/ui"` (`tokens.json`, `dashboard.css`, `shell.html`).
- `tokens = "assets/ui/tokens.json"` (DTCG 2025.10 JSON).
- `theme = "dark"` (`dark` | `light`), `contrast = "standard"` (`standard` | `more`), `refresh_sec = 1`.

## Typed Primitives

- Resolve DTCG JSON into `DesignTokens` and emit CSS variables strictly from tokens.
- Compose views with typed `UiNode` primitives (`UiPage`, `UiCard`, `UiTable`, `UiBadge`) and escape untrusted text.

```prpl
type DesignTokens = {
    surface: text,
    accent: text,
}

type UiNode = {
    kind: text,
    label: text,
    tone: text,
}

fn badge(tokens: DesignTokens, text_val: text): UiNode {
    return { kind: `badge`, label: text_val, tone: tokens.accent }
}

let tok: DesignTokens = { surface: `var(--bg)`, accent: `var(--accent)` }
let node = badge(tok, `OK`)
assert(node.kind == `badge` && node.tone == `var(--accent)`, `typed ui node`)
```
