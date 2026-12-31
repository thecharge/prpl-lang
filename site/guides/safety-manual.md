# PRPL Tool Safety Manual

This manual guides safety engineers who qualify PRPL binaries for embedded and critical systems.

It covers the `--profile safety-c11` subset, MC/DC runtime coverage, and fail-closed verification gates.

## 1. Qualification Scope

PRPL separates language compilation from freestanding C11 runtime execution.

The `--profile safety-c11` and `--profile embedded` modes emit strict ISO C11 code with zero dynamic heap allocation.

Every safety build produces three artifacts:

- A freestanding ELF object file compiled with `-std=c11 -ffreestanding -fno-builtin`.
- A public C11 header declaring `PRPL_WORST_CASE_STACK_BYTES` and MMIO helpers.
- A machine-readable `chip-assurance.json` certificate recording SHA-256 hashes and proof status.

## 2. MISRA-C:2012 and 2023 Subset

Emitted safety C11 adheres to a deterministic MISRA-C subset.

The backend enforces these rules before code generation completes:

- Zero recursion in user call graphs.
- Zero variable-length arrays or `alloca` calls.
- Zero OS syscalls or dynamic `malloc`/`free` calls.
- Checked integer arithmetic on all additions, subtractions, and multiplications.
- Explicit pointer `NULL` checks before every dereference.
- Volatile zeroization of cryptographic buffers before stack release.

Validate emitted C11 with `cppcheck`:

```sh
cppcheck --std=c11 --addon=misra --error-exitcode=1 build/firmware.embedded.c
```

A compliant build reports zero MISRA violations.

## 3. MC/DC Coverage on Embedded Runtimes

Safety-critical deployments need Modified Condition/Decision Coverage (MC/DC) on runtime support code.

PRPL scopes freestanding runtime execution to two compact files:

- `crates/prpl-backend-c11/c_src/embedded_slab.c` (static SRAM slab allocator and scope rewind).
- `crates/prpl-backend-c11/c_src/embedded_runtime.c` (freestanding fault handling and ring-buffer telemetry).

Measure MC/DC coverage using Clang and `llvm-cov`:

```sh
clang -std=c11 -fprofile-instr-generate -fcoverage-mapping -fcoverage-mcdc \
  -DPRPL_EMBEDDED_SLAB_BYTES=4096u formal/cbmc/embedded_scope.c -o /tmp/mcdc_harness
LLVM_PROFILE_FILE=/tmp/mcdc.profraw /tmp/mcdc_harness
llvm-profdata merge -sparse /tmp/mcdc.profraw -o /tmp/mcdc.profdata
llvm-cov report /tmp/mcdc_harness -instr-profile=/tmp/mcdc.profdata --show-mcdc-summary
```

Review uncovered branches and add targeted test vectors before releasing firmware.

## 4. WCET Stack Budgeting and `@stack_bytes(N)`

PRPL proves worst-case stack bounds at compile time using `-fstack-usage` sidecars and PIR call-graph analysis.

Every `extern fn` driver hook needs an explicit `@stack_bytes(N)` annotation:

```prpl
@stack_bytes(128)
extern fn board_uart_tx(byte: int): int
```

Builds fail closed when any `extern fn` omits `@stack_bytes(N)` or declares a zero budget.

Builds also fail closed when `worst_case_stack_bytes` exceeds the board reservation.

## 5. Static SRAM Bounds and Formal Proofs

The freestanding allocator uses a fixed static buffer sized by `PRPL_EMBEDDED_SLAB_BYTES`.

Scoped memory blocks rewind `prpl_slab_offset` on exit and release zero bytes to any OS heap.

PRPL verifies these invariants with CBMC bounded model checking:

```sh
cbmc --bounds-check --pointer-check --signed-overflow-check formal/cbmc/embedded_scope.c
```

The harness proves two safety properties:

- Zero SRAM leaks occur across nested `prpl_scope_end` rewinds.
- Zero `NULL` dereferences occur under out-of-memory exhaustion without `setjmp`.

## 6. Fail-Closed Fault Handling

Runtime faults trap immediately with deterministic fault codes:

- `F001`: Assertion failure.
- `F002`: Checked integer overflow or division by zero.
- `F003`: Out-of-bounds index access.
- `F005`: Scoped memory limit exceeded.
- `F008`: Static slab out of memory.

The embedded runtime records the fault code in `prpl_emb_stderr_ptr()` and halts safely.

## 7. Security and Cryptographic Compliance

Safety builds enforce native compiler hardening flags where the target supports them.

Supported flags include `-fstack-protector-strong`, `-ftrivial-auto-var-init=zero`, `-fstack-clash-protection`, Full RELRO, NX stack, and PIE.

Under `PRPL_FIPS=1`, non-FIPS algorithms such as `ChaCha20-Poly1305`, `BLAKE3`, and `PASETO v4` fail closed.

AES-256-GCM uses constant-time algebraic S-boxes, branchless GHASH, and volatile key zeroization.
