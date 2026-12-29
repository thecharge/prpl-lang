# Specification: GPU Embedded And Compiler Parity

## Purpose

Define the gpu embedded and compiler parity requirements for PRPL.

## Requirements

### Requirement: Usable GPU kernel compilation and driver execution
`prpl-backend-gpu` SHALL compile `@gpu` kernels into valid SPIR-V, WGSL, and PTX modules, execute them via real GPU drivers (`wgpu` / Vulkan / CUDA), verify exact integer and `<= 1e-6` float parity against the CPU oracle, and report any software-adapter fallback explicitly rather than silently stubbing.

#### Scenario: GPU kernel executes with verified CPU parity
- **WHEN** a PRPL program with `@gpu` runs a vector/matrix kernel via `prpl run` or `prpl build`
- **THEN** the runtime executes the compiled GPU module on the active driver and matches CPU reference outputs within `0` error for integers and `<= 1e-6` for floats

### Requirement: Freestanding bare-metal MCU silicon support with selectable external Board Definition TOMLs
The compiler SHALL cleanly separate built-in freestanding MCU silicon targets (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307` with zero host-libc/POSIX/pthread/malloc dependencies and static `FixedSlab` arena bounds) from selectable external Board Definition TOML files (`boards/*.toml` or project `board.toml`, selected via `pkg.toml` or `--board`) that declare physical pins, ports (`led`, `uart0`, `i2c0`, `spi0`, `pwm0`, `adc0`), pin muxing, and flash/RAM/clock limits. `prpl-check` and `prpl-lsp` SHALL recognize the selected board TOML and expose intuitive, human-readable `board.*` port/pin APIs with autocomplete, hover pinout docs, and compile-time pin-conflict checks.

#### Scenario: MCU firmware compiles freestanding using a selectable Board Definition TOML recognized by LSP
- **WHEN** a project selects a board TOML (e.g., `board = "boards/esp32c3-devkit.toml"`) and references `board.led` and `board.uart0`
- **THEN** `prpl-lsp` provides intuitive autocomplete and pinout hover for `board.led` and `board.uart0`, `prpl-check` catches duplicate pin assignments at compile time, and `prpl build` produces a freestanding ELF/object with zero undefined POSIX/pthread/malloc symbols that passes QEMU/HIL verification

### Requirement: Elimination of incremental build cliff and true-state debugging
The compiler SHALL eliminate the 90× incremental build latency cliff (`7.8 ms -> 706 ms`), fix the VM `prpl dap` pre-execution state bug, and emit `-g` `#line` DWARF debug info for native C11 debugging via `gdb`/`lldb`.

#### Scenario: VM DAP and native DWARF report exact current-line state
- **WHEN** a user steps to line 2 in `prpl dap` (VM) or inspects variables in `gdb`/`lldb` on a `-g` native binary
- **THEN** only variables already initialized before line 2 are visible with their exact runtime values
