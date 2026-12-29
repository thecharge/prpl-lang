# `Turing`-Completeness Gate

PRPL ships an automated `Turing`-completeness gate.
The gate proves universal computation with bit-exact parity across six backends.
Every proof program runs in pure, mutation-free PRPL Level 3.

## Proof Programs

The gate executes three standalone PRPL programs under `assets/prpl/turing/`.

| File | Model | Proof Role |
| :--- | :--- | :--- |
| `turing_machine.prpl` | Universal `Turing` Machine | Runs three classic `Turing` machines under bounded steps and memory. |
| `rule110.prpl` | Rule 110 Automaton | Evolves 64 cells for 32 generations using pure generators. |
| `rule110_lite.prpl` | Rule 110 Kernel | Runs the same 32-generation Rule 110 step in integer bits. |

### Universal `Turing` Machine

`assets/prpl/turing/turing_machine.prpl` defines a typed Universal `Turing` Machine engine.
It uses `enum Dir`, `type Transition`, and `type MachineResult`.
Bounded `max_steps` and `mem.limit` keep execution deterministic and safe.

The engine runs three classic machines:

1. Binary incrementer maps `10111` to `11000` in 10 steps.
2. Unary addition maps `111011` to `11111` in 8 steps.
3. Busy Beaver `BB(3)` halts in 14 steps with 6 ones.

### Rule 110 Cellular Automaton

Cook proved Rule 110 `Turing`-complete in 2004.
`assets/prpl/turing/rule110.prpl` simulates 64 cells across 32 generations.
It prints the 64-bit final state and exact popcount of 24.

`assets/prpl/turing/rule110_lite.prpl` computes the same 32 generations with bit operations.
Its final integer mask is `8571017759` with popcount `24`.
Both Rule 110 programs match bit for bit.

## Multi-Backend Parity Proof

`scripts/verify_turing_gate.py` verifies six execution and compilation targets in one command.
The gate fails if any backend differs by one byte.

| Surface | Invocation | Verified Invariant |
| :--- | :--- | :--- |
| Tier-0 VM | `prpl run --vm --level 3` | Reference oracle for all three proof programs. |
| Native C11 | `prpl run --backend c11 --level 3` | Bit-exact stdout parity with the Tier-0 VM. |
| Native LLVM | `prpl run --backend llvm --level 3` | Bit-exact stdout parity with the Tier-0 VM. |
| Browser WASM VM | `web/pkg/prpl_wasm_web.js` via Node | Bit-exact stdout parity in WebAssembly VM. |
| `wasm-lite` | `prpl build --backend wasm-lite` | Valid `< 4 KB` binary with `prpl.backend=wasm-lite` tag. |
| Embedded MCU | `prpl build --profile embedded` | ARM and RISC-V freestanding objects with zero OS syscalls. |

## Run the Gate Locally

Run the formatting, type, and multi-backend checks from the repository root.

```sh
target/debug/prpl fmt --check assets/prpl/turing/
target/debug/prpl check --level 3 assets/prpl/turing/turing_machine.prpl assets/prpl/turing/rule110.prpl
python3 -B scripts/verify_turing_gate.py target/debug/prpl
```
