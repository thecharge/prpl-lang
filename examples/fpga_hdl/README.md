# FPGA & ASIC Hardware Module

This package models a decorator-free hardware controller in pure PRPL.
Pure functions describe combinational logic, and `controller_step` defines a four-state FSM.
The `hw/` directory provides pluggable board, IP core, and Sky130 PDK manifests.

## Run Simulation & Proofs

```sh
prpl check examples/fpga_hdl/main.prpl
prpl prove examples/fpga_hdl/main.prpl
prpl test examples/fpga_hdl/
```

## Hardware Manifests

- `hw/boards/ice40_hx8k.toml`: Lattice iCE40-HX8K 12 MHz clock and pin constraints.
- `hw/ips/uart_tx.toml`: Reusable UART transmitter IP core definition.
- `hw/pdks/sky130.toml`: SkyWater 130 nm standard-cell library and timing corners.

The `prpl-backend-hdl` crate lowers this module into IEEE 1800-2017 SystemVerilog and SVA assertions.
