# FPGA & ASIC Hardware Module

This package models a decorator-free hardware controller in pure PRPL.
Pure functions describe combinational logic, and `controller_step` defines a four-state FSM.
The `hw/` directory provides pluggable board, IP core, and Sky130 PDK manifests.

## Run Simulation & Unbounded Proofs

```sh
prpl check examples/fpga_hdl/main.prpl
prpl prove examples/fpga_hdl/main.prpl
prpl test examples/fpga_hdl/
```

## Unbounded Inductive Proof & Faulty-Controller Negative Control (`formal/`)

- `formal/controller_inductive.smt2`: Unbounded base-case + inductive-step QF_LIA proof (`z3 -smt2` returns `unsat`).
- `formal/controller_faulty_neg.smt2`: Faulty-controller negative control (`z3 -smt2` returns `sat` counterexample).
- `formal/faulty_controller_neg.prpl`: PRPL negative control (`prpl prove` fails closed with counterexample).
- `formal/controller_prove.sby`: SymbiYosys `mode prove` k-induction task (`smtbmc z3`) for emitted `controller.sv`.

## Hardware Manifests

- `hw/boards/ice40_hx8k.toml`: Lattice iCE40-HX8K 12 MHz clock and pin constraints.
- `hw/ips/uart_tx.toml`: Reusable UART transmitter IP core definition.
- `hw/pdks/sky130.toml`: SkyWater 130 nm standard-cell library and timing corners.

The `prpl-backend-hdl` crate lowers this module into IEEE 1800-2017 SystemVerilog and SVA assertions.
