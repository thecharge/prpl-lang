# Cross-Platform App, Design System, Embedded, and FPGA Guide

This step-by-step guide teaches you how to build every PRPL application target from scratch.
Each section gives you a real `pkg.toml`, complete compiling PRPL source, exact CLI build commands, and verified visual output.

Jump directly to your target platform:

- [1. Design System and W3C DTCG Tokens](#1-design-system-and-w3c-dtcg-tokens)
- [2. Build a Terminal UI (TUI) App](#2-build-a-terminal-ui-tui-app)
- [3. Build a Native Desktop App (Linux, macOS, Windows)](#3-build-a-native-desktop-app-linux-macos-windows)
- [4. Build a Mobile App (Android 15 and iOS FFI)](#4-build-a-mobile-app-android-15-and-ios-ffi)
- [5. Build a TV (10-Foot Living-Room) App](#5-build-a-tv-10-foot-living-room-app)
- [6. Build a Web and WebAssembly (WASM) App](#6-build-a-web-and-webassembly-wasm-app)
- [7. Build an Embedded Microcontroller (MCU) App](#7-build-an-embedded-microcontroller-mcu-app)
- [8. Build an FPGA and Hardware Description (HDL) Module](#8-build-an-fpga-and-hardware-description-hdl-module)

## 1. Design System and W3C DTCG Tokens

PRPL drives terminal, desktop, mobile, TV, and web interfaces from one W3C DTCG token contract.
Store shared palette primitives in `assets/ui/tokens.json` and prove WCAG 2.1 contrast mathematically with Z3.

### Step 1: Create `pkg.toml`

```toml
[package]
name = "my_design_system"
version = "0.1.0"
level = 3
license = "MIT"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

### Step 2: Write `main.prpl` with `std/ui` tokens and Z3 contrast proofs

```prpl
use `std/json`
use `std/ui`

export fn wcag_meets_ratio(l1: int, l2: int, min_ratio_x100: int): bool {
    if l1 < 0 || l2 < 0 || l1 > 10000 || l2 > 10000 {
        return false
    }
    if l1 >= l2 {
        return (l1 + 500) * 100 >= min_ratio_x100 * (l2 + 500)
    }
    return (l2 + 500) * 100 >= min_ratio_x100 * (l1 + 500)
}

export fn wcag_aa(fg_lum: int, bg_lum: int): bool {
    return wcag_meets_ratio(fg_lum, bg_lum, 450)
}

export fn wcag_aaa(fg_lum: int, bg_lum: int): bool {
    return wcag_meets_ratio(fg_lum, bg_lum, 700)
}

prove `wcag_aaa_implies_aa` {
    let fg: int = any()
    let bg: int = any()
    if fg >= 0 && fg <= 10000 && bg >= 0 && bg <= 10000 {
        if wcag_aaa(fg, bg) {
            assert(wcag_aa(fg, bg), `AAA contrast implies AA`)
        }
    }
    assert(wcag_aaa(9101, 242), `dark theme text meets AAA`)
    assert(wcag_aa(5627, 242), `dark theme accent meets AA`)
}

fn main() {
    let raw = json.format({
        role: {
            accent: { dark: `#f8bb5c` },
            surface: { dark: `#2b2b2b` },
        },
    })
    let tokens = ui.tokens_load(raw)
    print(ui.tokens_css_vars(tokens))
}
```

### Step 3: Check, prove, and run

```bash
prpl check main.prpl
prpl prove main.prpl
prpl run --vm main.prpl
```

### Step 4: Inspect the live Design System Studio

Open the interactive [Design System Studio](../design-system.html) to test light, dark, and high-contrast themes live.
Inspect render timings and Z3 proof counts in the [Design System and TUI benchmark suite](../benchmarks.html?suite=design_tokens_tui).
Explore the full shipped package in `examples/prpl_design/` and `examples/design_tokens_tui/`.

## 2. Build a Terminal UI (TUI) App

Build fast, deterministic terminal apps using `std/ui` ANSI roles and pure state reducers.
Test terminal rendering portably with `ui.strip_ansi(...)` so assertions never break across CI terminals.

### Step 1: Create `pkg.toml`

```toml
[package]
name = "my_tui_app"
version = "0.1.0"
level = 2
license = "MIT"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

### Step 2: Write `main.prpl` with ANSI components and state updates

```prpl
use `std/ui`

fn clamp_temp(temp: int): int {
    if temp < 16 {
        return 16
    }
    if temp > 30 {
        return 30
    }
    return temp
}

fn step_temp(temp: int, key: text): int {
    if key == `+` {
        return clamp_temp(temp + 1)
    }
    if key == `-` {
        return clamp_temp(temp - 1)
    }
    return temp
}

fn status_badge(label: text, ok: bool): text {
    let color = ok ? `green` : `red`
    return ui.ansi_style(`[{label}]`, color)
}

fn main() {
    let width = ui.term_width()
    let target = step_temp(21, `+`)
    let badge = status_badge(`ONLINE`, true)
    print(`{badge} Target: {target} C (width={width})`)
}

@unit
test `TUI reducer and ANSI stripping stay deterministic` {
    assert(step_temp(21, `+`) == 22, `plus increments target`)
    assert(step_temp(30, `+`) == 30, `upper bound clamps at 30`)
    let badge = status_badge(`PASS`, true)
    assert(ui.strip_ansi(badge) == `[PASS]`, `ANSI codes strip cleanly`)
}
```

### Step 3: Check, test, and build the native binary

```bash
prpl check main.prpl
prpl test main.prpl
prpl build main.prpl -o ./my_tui_app
```

### Step 4: Run in your terminal and inspect the live capture

```bash
./my_tui_app
prpl run --vm examples/design_tokens_tui/main.prpl -- --terminal + settings eco heat
```

![PRPL Titan CLI terminal user interface running live slash commands and side panel in gnome-terminal](../assets/design-system/tui-titan-cli.webp)

*Real `gnome-terminal` runs the compiled `examples/titan_cli/` TUI with live `/help`, `Tab`, `/config`, and `/mode` commands.*

## 3. Build a Native Desktop App (Linux, macOS, Windows)

Compile your PRPL UI core into a native shared library with `prpl build --shared`.
Link the generated C ABI library into Linux X11/Wayland, macOS AppKit, or Windows Win32 hosts.

### Step 1: Create `pkg.toml`

```toml
[package]
name = "my_desktop_core"
version = "0.1.0"
level = 3
license = "MIT"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

### Step 2: Write `main.prpl` exporting a verified desktop layout solver

```prpl
export fn desktop_inset(): int {
    return 24
}

export fn desktop_content_width(viewport_w: int): int {
    let avail = viewport_w - 2 * desktop_inset()
    if avail < 1 {
        return 1
    }
    return avail
}

export fn desktop_content_height(viewport_h: int): int {
    let avail = viewport_h - 2 * desktop_inset()
    if avail < 1 {
        return 1
    }
    return avail
}

prove `desktop_safe_area_never_overflows` {
    let w: int = any()
    let h: int = any()
    if w >= 1024 && w <= 2560 && h >= 720 && h <= 1440 {
        let cw = desktop_content_width(w)
        let ch = desktop_content_height(h)
        assert(24 + cw <= w - 24 && cw >= 976, `desktop horizontal bounds hold`)
        assert(24 + ch <= h - 24 && ch >= 672, `desktop vertical bounds hold`)
    }
}

export fn main() {
    print(`desktop=1440x900 -> {desktop_content_width(1440)}x{desktop_content_height(900)}`)
}
```

### Step 3: Prove and compile the shared native library

```bash
prpl check main.prpl
prpl prove main.prpl
prpl build --shared main.prpl -o libdesktop_core.so
```

On macOS pass `-o libdesktop_core.dylib`.
On Windows pass `-o desktop_core.dll`.

### Step 4: Link the native host window and verify the visual capture

Call the exported `desktop_content_width` and `desktop_content_height` symbols from your C, Rust, or Swift host window loop.

![PRPL native Linux desktop application running shared W3C DTCG design tokens and Z3-verified layout](../assets/design-system/desktop-native-linux.webp)

*Compiled `libprpl_app_desktop.so` runs on Linux X11 using `std/ui` tokens, Z3 proofs, and checked C-ABI calls.*

## 4. Build a Mobile App (Android 15 and iOS FFI)

Share one zero-GC PRPL core across Android NativeActivity/JNI and iOS XCFrameworks.
Every exported function rewinds its scoped arena automatically and returns explicit checked status codes.

### Step 1: Create `pkg.toml`

```toml
[package]
name = "mobile_ffi"
version = "1.0.0"
level = 3
license = "MIT"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

### Step 2: Write `main.prpl` with checked safe-area layout and buffer spans

```prpl
@pure
@hot
export fn safe_content_width(viewport_w: int, inset_left: int, inset_right: int): int {
    if viewport_w <= 0 || inset_left < 0 || inset_right < 0 {
        return 0
    }
    let total_inset = inset_left + inset_right
    if total_inset >= viewport_w {
        return 1
    }
    return viewport_w - total_inset
}

@pure
export fn prpl_view_span_valid(offset: int, count: int, stride: int, elem_bytes: int, total_bytes: int): bool {
    if offset < 0 || count < 0 || elem_bytes <= 0 || stride < elem_bytes || total_bytes < 0 {
        return false
    }
    if offset > total_bytes {
        return false
    }
    if count == 0 {
        return true
    }
    if elem_bytes > total_bytes - offset {
        return false
    }
    return count - 1 <= div(total_bytes - offset - elem_bytes, stride)
}

prove `mobile_portrait_safe_area_fits` {
    let w: int = any()
    let left: int = any()
    let right: int = any()
    if w >= 320 && w <= 480 && left >= 0 && left <= 44 && right >= 0 && right <= 44 {
        let cw = safe_content_width(w, left, right)
        assert(cw >= 232 && left + cw + right == w, `mobile safe area fits`)
    }
}

export fn main() {
    print(`mobile_width={safe_content_width(412, 16, 16)}`)
}
```

### Step 3: Prove and cross-compile for Android and iOS

```bash
prpl check main.prpl
prpl prove main.prpl
prpl build --shared --target aarch64-linux-android main.prpl -o libmobile_ffi.so
prpl build --shared --target aarch64-apple-ios main.prpl -o MobileFfi.xcframework
```

### Step 4: Package into an Android APK or Xcode app

Bundle `libmobile_ffi.so` inside `jniLibs/arm64-v8a/` for Android or link `MobileFfi.xcframework` in Xcode.
Follow the complete JNI, Jetpack Compose, and SwiftUI walkthrough in the [Android 15 and iOS Mobile Apps Guide](mobile-apps.md).
See the full shipped package in `examples/mobile_ffi/` and the [FFI and Interop Guide](ffi-and-interop.md).

![PRPL native Android 15 APK running compiled NativeActivity library on Pixel 6 emulator with live touch input](../assets/design-system/mobile-native-android.webp)

*Signed Android 15 APK (`dev.prpl.design`) runs PRPL-compiled `libprpl_android.so` on `Pixel_6_API_35` with live touch input.*

## 5. Build a TV (10-Foot Living-Room) App

Living-room TV interfaces need 48px overscan safe areas and trap-free D-pad navigation.
PRPL proves every D-pad focus transition stays in bounds and can always return to the root navigation bar.

### Step 1: Create `pkg.toml`

```toml
[package]
name = "tv_focus_app"
version = "0.1.0"
level = 3
license = "MIT"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

### Step 2: Write `main.prpl` with a Z3-verified D-pad focus graph

```prpl
// Nodes: 0 = Nav, 1 = Hero, 2 = PrimaryCta, 3 = Footer.
// Directions: 0 = Up, 1 = Down, 2 = Left, 3 = Right.

fn step_nav(dir: int): int {
    if dir == 1 {
        return 1
    }
    if dir == 3 {
        return 2
    }
    return 0
}

fn step_hero(dir: int): int {
    if dir == 0 {
        return 0
    }
    if dir == 1 || dir == 3 {
        return 2
    }
    return 1
}

fn step_cta(dir: int): int {
    if dir == 0 {
        return 1
    }
    if dir == 1 {
        return 3
    }
    if dir == 2 {
        return 0
    }
    return 2
}

fn step_footer(dir: int): int {
    if dir == 0 {
        return 2
    }
    if dir == 2 {
        return 0
    }
    return 3
}

export fn focus_step(node: int, dir: int): int {
    if node == 0 {
        return step_nav(dir)
    }
    if node == 1 {
        return step_hero(dir)
    }
    if node == 2 {
        return step_cta(dir)
    }
    if node == 3 {
        return step_footer(dir)
    }
    return 0
}

export fn escape_to_root(node: int): int {
    let s1 = focus_step(node, 0)
    let s2 = focus_step(s1, 0)
    return focus_step(s2, 0)
}

prove `tv_dpad_focus_is_trap_free` {
    let node: int = any()
    let dir: int = any()
    if node >= 0 && node <= 3 && dir >= 0 && dir <= 3 {
        let next = focus_step(node, dir)
        assert(next >= 0 && next <= 3, `focus target stays valid`)
        assert(escape_to_root(node) == 0, `every node returns to Nav`)
    }
}

export fn main() {
    print(`tv_next={focus_step(0, 1)}`)
}
```

### Step 3: Prove and compile for Android TV or Linux TV hosts

```bash
prpl check main.prpl
prpl prove main.prpl
prpl build --shared --target aarch64-linux-android main.prpl -o libtv_focus.so
```

### Step 4: Bind remote control D-pad events and inspect the 10-foot capture

Map remote `KEYCODE_DPAD_UP/DOWN/LEFT/RIGHT` events to `focus_step(current, dir)` and apply 48px safe-area insets.

![PRPL 10-foot living-room TV interface with Z3-verified D-pad focus graph and 48px safe-area insets](../assets/design-system/tv-10ft-focus.png)

*Z3 proves every D-pad focus target stays reachable with 48px overscan safe-area insets on 10-foot TV displays.*

## 6. Build a Web and WebAssembly (WASM) App

Compile pure PRPL logic directly to WebAssembly and drive browser DOM views with `std/ui` CSS variables.

### Step 1: Create `pkg.toml`

```toml
[package]
name = "my_wasm_app"
version = "0.1.0"
level = 2
license = "MIT"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

### Step 2: Write `main.prpl` for browser WebAssembly state and CSS output

```prpl
use `std/json`
use `std/ui`

export fn next_counter(value: int, delta: int): int {
    let updated = value + delta
    if updated < 0 {
        return 0
    }
    return updated
}

fn main() {
    let raw = json.format({ role: { accent: { dark: `#f8bb5c` } } })
    let tokens = ui.tokens_load(raw)
    print(ui.tokens_css_vars(tokens))
    print(`counter={next_counter(4, 1)}`)
}

@unit
test `WASM counter never drops below zero` {
    assert(next_counter(0, -1) == 0, `counter clamps at zero`)
    assert(next_counter(4, 3) == 7, `counter adds positive delta`)
}
```

### Step 3: Check, test, and build WebAssembly

```bash
prpl check main.prpl
prpl test main.prpl
prpl build --target wasm32-unknown-unknown main.prpl -o my_wasm_app.wasm
```

### Step 4: Run in the browser or launch the PRPL Browser IDE

Instantiate `my_wasm_app.wasm` in JavaScript or edit and run directly in the [Browser IDE](../ide/index.html).

![PRPL Browser IDE running the compiled Rust WebAssembly VM and interactive Tour of PRPL in Chrome](../assets/design-system/web-wasm-app.webp)

*Browser IDE (`site/ide/`) runs PRPL programs and Tour chapters live inside the compiled Rust WebAssembly runtime.*

## 7. Build an Embedded Microcontroller (MCU) App

Target STM32F4/H7, ESP32-C3/C6/C61, RP2040/RP2350, nRF52840, and CH32V003 with zero heap allocations and bounded static arenas.

### Step 1: Create `pkg.toml` and select a board manifest

```toml
[package]
name = "stm32_sensor_node"
version = "0.1.0"
level = 2
license = "MIT"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

Use a shipped board manifest such as `boards/st/stm32f4.toml` or `boards/espressif/esp32c6.toml`.

### Step 2: Write `main.prpl` for a zero-heap fixed-point IMU filter

```prpl
// Bare-metal STM32F4 / ESP32-C6 fixed-point low-pass IMU sensor filter.
fn ema_update(prev_q8: int, sample_q8: int): int {
    let bounded = sample_q8.clamp(0, 255)
    return div(prev_q8 * 3 + bounded, 4)
}

fn main() {
    let samples = [100, 120, 140, 160, 180, 200]
    let mut filtered = 100
    for s in samples {
        filtered = ema_update(filtered, s)
    }
    print(`stm32f4_filtered={filtered}`)
}

@unit
test `IMU EMA filter clamps out-of-range spikes` {
    assert(ema_update(100, 999) == 138, `input clamps at 255`)
    assert(ema_update(100, -50) == 75, `negative input clamps at 0`)
}
```

### Step 3: Check, test, and build bare-metal firmware

```bash
prpl check main.prpl
prpl test main.prpl
prpl build --profile embedded --board boards/st/stm32f4.toml main.prpl -o firmware_stm32f4.elf
prpl build --profile embedded --board boards/espressif/esp32c6.toml main.prpl -o firmware_esp32c6.elf
```

### Step 4: Simulate in QEMU or flash to hardware

Run `firmware_stm32f4.elf` under QEMU (`netduinoplus2`) or flash over ST-LINK or `espflash`.
Read [Chapter 14: Embedded MCUs](../language/14-embedded-mcus.md) and the [Embedded and Boards Guide](embedded-and-boards.md) for GPIO, SPI, I2C, and UART setup.

## 8. Build an FPGA and Hardware Description (HDL) Module

Write decorator-free combinational logic and finite state machines in pure PRPL.
Compile directly to IEEE 1800-2017 SystemVerilog with SVA assertions for SymbiYosys formal verification and FPGA synthesis.

### Step 1: Create `pkg.toml`

```toml
[package]
name = "fpga_hdl"
version = "1.0.0"
level = 3
license = "MIT"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

### Step 2: Write `main.prpl` with a 4-state hardware FSM and bounded counter proof

```prpl
export enum ControllerState {
    Idle
    Armed
    Active
    Fault
}

export fn next_count(count: int, enable: bool, limit: int): int {
    if limit <= 0 || count < 0 {
        return 0
    }
    if !enable {
        if count > limit {
            return limit
        }
        return count
    }
    if count >= limit {
        return limit
    }
    return count + 1
}

export fn controller_step(state: ControllerState, enable: bool, clear: bool, fault: bool): ControllerState {
    if fault {
        return ControllerState.Fault
    }
    if state is ControllerState.Fault {
        return clear ? ControllerState.Idle : ControllerState.Fault
    }
    if state is ControllerState.Idle {
        return enable ? ControllerState.Armed : ControllerState.Idle
    }
    if state is ControllerState.Armed {
        return enable ? ControllerState.Active : ControllerState.Idle
    }
    return clear ? ControllerState.Idle : ControllerState.Active
}

prove `counter_never_exceeds_limit` {
    let c: int = any()
    let lim: int = any()
    if c >= 0 && lim >= 1 && c <= lim {
        let nxt_en = next_count(c, true, lim)
        let nxt_hold = next_count(c, false, lim)
        assert(nxt_en >= c && nxt_en <= lim, `enabled step stays bounded`)
        assert(nxt_hold == c, `disabled step holds value`)
    }
}

export fn main() {
    let c = next_count(3, true, 10)
    print(`hdl_count={c}`)
}
```

### Step 3: Simulate, prove, and lower to SystemVerilog

```bash
prpl check main.prpl
prpl prove main.prpl
prpl test examples/fpga_hdl/
prpl build --backend hdl main.prpl -o controller.sv
```

### Step 4: Verify with SymbiYosys and synthesize for FPGA or ASIC

Run SymbiYosys (`sby`) on the emitted SystemVerilog and SVA assertions, then synthesize with `hw/boards/ice40_hx8k.toml` or `hw/pdks/sky130.toml`.
Inspect the full hardware package in `examples/fpga_hdl/` and the [GPU and Embedded Hardware Guide](gpu-and-embedded.md).

See also [Chapter 1: Install and Hello World](../language/01-hello-and-install.md) and [`std/ui`](../std/ui.md).
