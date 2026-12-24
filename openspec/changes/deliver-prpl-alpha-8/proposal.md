## Why

PRPL users need to express flexible data shapes where they define their types.
The current reference breaks operator tables, promises unavailable calls and assumes readers already understand execution.
Developers also need portable builds and native data workflows with measurable resource costs.
The [release review](review.md) records current failures, target boundaries and beta dependencies.

## What Changes

- Apply the [combined review](combined-review.md) within alpha.8. Pass the nine gates in order, starting with tests, proof verdicts and local engine comparisons. Compare every applicable test and generated program across engines before accepting performance results.
- Validate package settings across commands and workspaces, keep structured logs and request traces consistent, and verify formatting, regular expressions, JSON, text and collection behavior.
- Verify [collection storage, optimizer passes and binary size](optimizations.md) across the provider matrix, including embedded callers and comprehensions.
- Use checked ranges, ownership, effects, last uses and proofs from one PIR analysis. Measure block lists, compact columns, dictionaries, planned memory and checked SIMD against [identical orders](orders-lab.md).
- Implement the [cycle review](cycles.md) following the initial investigation. Implement a bounded shared stack for embedded tasks and report its worst-case size. Verify current packaging and documentation against one release version.
- Write literal fields, computed keys, mapped types and open records inside a type declaration.
- Apply TypeScript's index rules to every named property. Keep mapped bodies separate from ordinary fields.
- Derive fields with `keyof`, indexed access, optional and readonly modifiers, and key remapping.
- Support local names for package and standard library imports.
- **BREAKING** Make Boolean `or` short-circuit like `||`. Preserve optional, result and control-flow recovery. Diagnose affected alpha.7 programs during migration.
- Expose integer masks, complements, shifts and XOR as expressions. Keep `^` for exponentiation.
- Expose typed, enumerable countries and currencies. Return useful parsed data for other validators.
- Add calendar and instant types, parsing, reformatting, arithmetic and named zones.
- Start with host time. Query an NTP server only when configured.
- Rebuild the README and syntax reference around complete programs, expected results, mistakes and repairs.
- Separate documentation, web development, examples, experiments and performance. Remove “Choosing PRPL for a data tool” and its links.
- Explain slices, spreads, concurrency limits, memory and compiled tracing from first principles.
- Replace speculative illustrations with inspectable executions. Keep the three working homepage projects and five demos.
- Fix HTTP read admission, concurrent failover evidence, memory reporting and the measured regex cache cost.
- Use a shared component library for the Web guide, documentation, IDE and Performance Lab.
- Qualify four hosted platforms and seven embedded presets. Separate build, emulation and physical execution results.
- Check CPU vector dispatch and add explicit NVIDIA CUDA and AMD ROCm execution paths for supported kernels.
- Share typed buffers across PRPL, C, Python, Arrow and device consumers with explicit ownership.
- Extend the existing BPE project through training, streaming inference, native bindings and independent model compatibility tests.
- Port selected NumPy, pandas, Matplotlib and SciPy operations to native PRPL modules.
- Share scalar and array math across hosted CPUs, WASM, constrained devices and supported GPU kernels.
- Schedule work across cores, sockets, NVIDIA and AMD devices under explicit worker and memory limits.
- Allow isolated assembly kernels per architecture and calling convention after comparison with the fastest verified native alternative.
- Publish executable lessons from embedded linking through GPU dispatch and a complete scientific analysis.
- Add an interactive agent terminal with live process metrics, change review and resumable sessions.
- Expand the finance ledger to reconcile real transactions and qualify a billion-event run with bounded memory.
- Turn household power readings and trip fares into reproducible signal and demand analyses.
- Extend the native gateway with a working API, streamed responses, supervised recovery and independent delivery checks.
- Build a reusable embedded library and qualify ESP32-C61-DevKitC-1 separately from the seven existing presets.
- Add CAN, CAN FD, USB host and device support, serial buses, storage, analog, audio, timing, display, networking and DMA.
- Check board selection and port compatibility before emitting embedded code. Track physical driver evidence separately.
- See [five project walkthroughs and measurements](projects.md) for user journeys, datasets, limits and failure cases.
- See the [research and API selection](research.md) and [implementation sequence](tasks.md) for precise limits.
- Follow the [qualification plan](qualification.md) and trace [the original 87 items](migration.md) to their current checks.

## Capabilities

### New Capabilities

- `language-learning-and-reference` gives readers a tested route from their first command to the full reference.
- `execution-guides` explains runtime behavior using the exact programs and events readers can reproduce.
- `native-data-science` defines numeric arrays, labeled data, scientific algorithms and plots.
- `native-math-and-scheduling` defines numeric precision, CPU placement, device groups and native kernel selection.
- `buffer-interop` defines ownership and exchange contracts for foreign consumers.
- `byte-level-tokenization` defines the production acceptance criteria for the existing BPE project.
- `web-design-system` defines shared controls, rendering and interaction evidence.
- `performance-projects` connects usable native examples to reproducible measurements in the Performance Lab.
- `embedded-peripherals` defines portable device operations, board compatibility and the ESP32-C61 acceptance path.

### Modified Capabilities

- `compiler-frontend-and-pir` gains record comprehensions, literal types, Boolean disjunction and integer operators.
- `package-and-toolchain-ecosystem` gains import aliases, discoverable validation data and temporal APIs.
- `verification-testing-and-appsec-pipeline` checks migration, rendered content and the alpha.8 distribution.
- `backend-facade-and-targets` gains hosted distribution, firmware, SIMD and accelerator qualification.
- `memory-and-execution-runtime` gains measurable memory, HTTP and workload guarantees.

## Impact

Implement [cycle handling](cycles.md) for user code, production imports, tests and optimization. Diagnose invalid cycles with their dependency paths and preserve legal recursion.

The change spans grammar, typing, metadata, lowering, execution engines, packages, editor services and generated publications.
Registry and time-zone data need versioned sources, redistribution review and offline tests.
Network time requires explicit permission and isolated test endpoints.
Alpha.7 remains the compatibility baseline. This change carries no publication approval.
Hardware qualification needs independent device access. Reference tools run outside shipped programs.
Migrate Boolean operations, elementwise list arithmetic, unchecked optional comparisons, heterogeneous lists and mismatched error fallbacks.
Enforce the [type review](types-review.md) for user programs, packages, builtins and callable values. Retain the runtime checks when a static proof is unavailable.
