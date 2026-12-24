## Context

Alpha.7 commit `058595f` provides the baseline. Its published reference matched `site/PRPL-Syntax.html` byte for byte.
See [observations and lesson drafts](evidence.md) for executable examples and the failures behind this proposal.
All alpha.8 snippets here describe proposed syntax.

## Goals / Non-Goals

Keep constraints beside the data they describe. Explain a complete program before presenting a catalog of symbols.
Provide the same field information during editing, validation, execution, serialization and debugging.
Keep TypeScript familiarity where it fits PRPL's checked data and deterministic runtime.
JavaScript coercions, arbitrary compile-time program execution and automatic changes to the host clock are outside this change.

## Decisions

### Preserve evidence when specializing storage and loops

Follow the [nine-stage acceptance order](combined-review.md#stage-order-and-acceptance). Start with independent failing and passing test and proof controls. Gate range storage experimentally.
Bound every optimization by facts that still hold at the instruction where it runs.
Preserve ordered effects, cleanup, the first diagnostic and successful memory budgets.
Use [the optimization decisions](optimizations.md) for proof obligations, benchmarks and fallback rules.
See [the five-stage verified compiler architecture](compiler-architecture.md) for the end-to-end SIMD lexer, SoA AST, ART interner, polyhedral loop optimizer, E-graph saturation, CEGIS superoptimizer, direct LLVM IR, GPU/VM/WASM/container/embedded multi-target lowering, Alive2 validation, and differential fuzzing pipeline.
The [cycle investigation](cycles.md) precedes implementation of C1–C10 and the associated checks in section 23. Complete R36 in the size and release stage using target frame records and a bounded task and interrupt schedule. Keep resumable state separate from the shared stack.

### 1. Use TypeScript's field and index rules

This first declaration illustrates a conflict.

```prpl
type Test = {
    [`test`]: int,
    [k: text]: int,
    `key_name`: `value`
}
```

The [TypeScript index signature rule](https://www.typescriptlang.org/docs/handbook/2/objects.html#index-signatures) covers every matching field.
Reading `key_name` through a text key would promise an integer and return text.
Reject that declaration. Point to both the field and the index.

Choose a wider union if the entire object accepts integers and the literal `value`.

```prpl
type Test = {
    [`test`]: int,
    [k: text]: int | `value`,
    `key_name`: `value`
}

let row: Test = { test: 2, key_name: `value`, retries: 3 }
print(row[`key_name`])
```

Choose a nested dictionary when every counter must be an integer.

```prpl
type Report = {
    test: int,
    key_name: `value`,
    counts: { [k: text]: int }
}

let report: Report = { test: 2, key_name: `value`, counts: { retries: 3 } }
let retries = report.counts[`retries`] or 0
print(report.test + retries)
```

| Expression or declaration | Proposed meaning |
| --- | --- |
| `test`, `` `test` ``, `` [`test`] `` | The same field. Reject two direct declarations of it. |
| `` `x-rate-limit`?: int `` | An optional header. Use bracket access for punctuation. |
| `[k: text]: int` | Every present text key has an integer value, including explicitly declared fields. |
| `{ [k in text]: int }` | A mapped type over the text domain. |
| `[k in Status]: bool` | One required flag per member of a finite key domain. |
| `[k in keyof T]?: T[k]` | An update that preserves each field's value constraints. |
| `readonly [k in keyof T]: T[k]` | Prevent writes through this view. |
| `T[keyof T]` | The union of readable values, including absence for optional members. |

```prpl
type Status = `ready` | `waiting` | `failed`
type Counts = { [k in Status]: int }
type Patch<T> = { [k in keyof T]?: T[k] }
type Labels<T> = { [k in keyof T as `label_{k}`]: text }

let counts: Counts = { ready: 3, waiting: 1, failed: 0 }
let update: Patch<Counts> = { waiting: 2 }
let next: Counts = { ...counts, ...update }
print(next.waiting)
```

Borrow [mapped types](https://www.typescriptlang.org/docs/handbook/2/mapped-types.html) and add PRPL's existing spread and intersection semantics.
Keep the mapped body separate. Combine finite maps with named fields through intersection or spread.
For `[k in some text]`, suggest an index signature or a mapped type over a declared key union.
Do not introduce a wildcard exception for named properties.
Permit text, Boolean and integer literals, discriminated unions, finite enum keys, projections, nested records and bounded generics.
Only fold pure, statically known text expressions for singleton keys. Remapping may interpolate finite binder keys.
Reject nonconstant singleton keys, open remapping, unbounded recursion and ambiguous overlaps at the originating declaration.
Keep existing rightmost spread precedence. Omitted patch fields leave existing fields intact. Check present null separately.
Preserve existing validation refinements through projection. Preserve mapped modifiers unless explicitly added or removed.
Distinguish `T[]`, `T[3]` and `T[N]` shapes from indexed access using the resolved binder kind.
Parse ambiguous names once with source spans. Reject unresolved ambiguity with a local repair.
Resolve `keyof` and `readonly` contextually, preserving existing identifiers.

Represent explicit fields, mapped binders and index signatures separately in the type checker.
Expand bounded maps once per substitution, memoize results and report exhaustion before allocating oversized shapes.
Share resolved metadata with PIR, validators, editors and documentation. Keep closed record layouts unchanged.
Validate all fields against the index before projection. Preserve narrower declared types on known keys.
Follow TypeScript with strict checks, exact optional properties and unchecked indexed access diagnostics.
Dynamic text lookup on Test can return an integer, the named literal or absence.
Check known writes against the named field. Check a dynamic text write against the index value type, as TypeScript does.
At runtime, validate the resolved field before storing a dynamic value. This preserves PRPL's checked data contract.
For example, assigning 8 through a text variable succeeds for `retries` and fails for `key_name`.
Invalidate presence facts after relevant writes and aliasing calls.
Preserve extra fields across typed reads, updates, serialization, arena promotion and round trips.
Report the full failing path in nested data and keep the prior value after rejected writes.

### Correctness across execution engines

Use the [December 23 resolution register](resolution.md) to check existing work before accepting it.
Generate bounded, deterministic programs with independent expected output. Run the same bytes through the candidate VM and native compiler.
Compare status, output, errors, cleanup order and recovered state. Save the failing seed and source for replay.
Share type metadata through PIR. Preserve nested bounds, source locations and checked writes through lowering.
Check cleanup at each control transfer and ownership boundary. Compare logical memory charges separately from resident bytes.
Keep local review, push and distribution checks active. Measure speed only after verifying the outputs.

### 2. Separate Boolean logic, error handling and integer operations

The existing parser places bare `or` below pipelines and ternaries. `||` binds above both.
Keep an unresolved word operator with operand boundaries until checking determines its role.
Resolve from the left operand's declared domain before flow narrowing. Preserve parentheses and avoid evaluating operands during resolution.
For plain Boolean operands, lower to the same lazy branch as `||`, with the same grouping.
For optional or fallible values, keep low-precedence recovery. A present false value survives fallback.
Keep `or return`, `or exit`, `or stop`, `or skip` and result types separate.
An ambiguous generic needs explicit narrowing. Show both repairs in diagnostics.
Audit every existing Boolean default. A migration check must identify changed results and newly evaluated effects before conversion.
Preserve old plain-Boolean behavior with the original left expression when the old right side was unreachable.

| Proposed integer expression | Result |
| --- | --- |
| `5 & 3` | 1 |
| `5 \| 3` | 7 |
| `5 xor 3` | 6 |
| `~0` | -1 |
| `1 << 3` | 8 |
| `-8 >> 2` | -2 |
| `-1 >>> 63` | 1 |
| `2 ^ 3` | 8 |

Use contextual `xor` to preserve power. Keep existing `std/bits` operations and their documented count rules.
Shifts bind below addition and above comparisons. Place AND, XOR and OR below equality and above Boolean AND, in that order.
Complement follows unary precedence. Parenthesize mask comparisons in lessons. Reject mixed Boolean and integer operands.
For signed 64-bit int, use fixed-width patterns and discard shifted-out bits. Reject counts outside 0 through 63.
Use unsigned C intermediates and explicit sign extension. Check each other advertised integer width independently.
Keep type unions, intersections, generic closers, units, pipelines and comparisons unambiguous in both parsers.

### 3. Bind imported names locally

```prpl
use `std/iso` as ids
use `std/time` as clock
```

Keep backtick paths. Store a separate alias span in the use declaration and resolve exports through a file-local name.
Package identity, locked versions, capability checks and module initialization use the canonical resolved path.
Reject duplicate local bindings and private members. Support aliased types, values and functions in native and browser tooling.
Textual substitution would also rename unrelated symbols and corrupt source locations.

### 4. Distinguish well-formed codes from registered values

Keep alpha.7 normalizers for compatibility. Describe exactly which checks each performs.
Generate `iso.CountryCode`, `iso.CurrencyCode`, records and indexes from the same reviewed data snapshots.
Expose `iso.countries()`, ``iso.country(`BG`)``, `iso.currencies()` and ``iso.currency_info(`EUR`)``.
Use immutable, sorted data with a source, version, license, checksum and replacement procedure.
Return names, alphabetic and numeric codes, plus currency minor units where defined. Preserve leading zeros.
Model country and currency associations as versioned data, allowing multiple currencies and historic changes.
Supply typed results for non-enumerable domains, such as a parsed address, telephone number or semantic version.
Inventory every reference entry against the compiler. Implement missing documented validators with explicit scope and tests.
Keep unsupported claims out of generated reference pages until the operation passes.

### 5. Treat a date, an instant and a clock as different things

Use [Temporal's separation of concepts](https://tc39.es/proposal-temporal/docs/) for Instant, PlainDate, PlainTime, PlainDateTime, ZonedDateTime and Duration.
Keep existing millisecond APIs. Define explicit unit conversions, precision loss, overflow handling and round-trip behavior.
Use pinned [IANA zone data](https://www.iana.org/time-zones). Reject gaps and folds by default. Allow explicit earlier or later resolution.
Calendar days follow local dates. Elapsed hours measure an exact duration. Keep monotonic elapsed time independent.
Support custom parse and format patterns with literal separators, offsets, fractional precision and deterministic defaults.
For example, convert `2026-01-15T12:05:00Z` to `15/01/2026 14:05 +02:00` in Europe/Sofia.
Show how to convert back to the same instant, with seconds included when needed.

Read the operating system wall clock first. Use it directly when no NTP server is configured.
For configured reads, sample the host clock and query only the configured NTP endpoint.
Provide host, port, deadline and retry limit in typed project configuration. Keep server operation outside this change.
Use [RFC 5905](https://datatracker.ietf.org/doc/html/rfc5905) timestamp semantics. Return a sample with offset, delay, source, quality and uncertainty.
Check network permission before resolving the name. Imports, formatting and unconfigured clock reads must never start network activity.
Use loopback responders in tests. Reject mismatched replies, invalid quality and stale timestamps. Bound retries and close sockets.
Report a failed query with the original host sample, source and reason. Let callers reject host fallback.
Never set the machine clock or present a plain network sample as authenticated time.

### 6. Give each reader a predictable path

| Destination | First decision |
| --- | --- |
| Start | Run in the browser or install locally. Both paths lead to one program and its test. |
| Learn | Follow the language book from values to types, collections, errors and execution. |
| Reference | Look up syntax, operators, packages, standard modules, configuration and diagnostics. |
| Guides | Build a data pipeline, web service or compiled binary. Inspect concurrency, memory and tracing. |
| Examples | Open runnable projects. Group design system, Pulse, OpenTUI and interactive experiments in a separate lab. |
| Performance | Inspect recorded workloads, methods and reproduction commands. |

Use consistent section labels, breadcrumbs, current-page state, scoped previous and next links, and search results showing their section.
Keep the IDE accessible throughout. Preserve the existing homepage hero, three direct project links and five demos.
Give Web a named route from Guides and Examples. Include HTTP, browser UI, WASM and the boundary between them.
Remove the comparison article from sources, generators, search, footer, recording scripts and required-page inventories.
Preserve useful incoming links with an unlisted redirect to the relevant guide. Test the final destination.

Open the syntax reference with a runnable program and a searchable index. Give each construct its own stable anchor.
Show the question, smallest complete answer, output, one failed edit and recovery before advanced combinations.
Use narrow comparison tables for lookup. Move long examples into formatted blocks with working project links and fixtures.
Parse escaped separators and variable-length code spans in every renderer. Reject mismatched row widths during generation.
Keep public docs and embedded IDE help consistent. Preserve readers' copy and paste text.
Generate README, quickstart and books through their owners. Explain prerequisites before jargon and show how to read the output.

### 7. Make visual explanations inspectable

Inventory each illustration and claim, including SVGs, diagrams and animations. Remove unsupported artwork.
Use an event list tied to source lines and inputs. Show the previous state, action and resulting change.
Give readers controls to step, replay and change inputs. Show equivalent text and a keyboard-accessible event table.
Label captures and live runs. Distinguish observed timing from guaranteed ordering and logical bytes from process memory.
Use actual indexed values for slices. Show worker limits, start, completion and ordered emission for cap.
Show allocation ownership, budget, promotion, release, failure and retry for memory.
Trace an actual HTTP exchange and annotate build and runtime spans separately.
For distributed and hardware examples, label the exact backend and preserve a verifiable capture when live execution is unavailable.
A missing trace must show an unavailable state. Never substitute invented values or a decorative animation.

## Risks / Trade-offs

- Broader type inference can slow editing. Bound expansion and compare large workspace completion times against alpha.7.
- Mixed operators can alter meaning. Freeze precedence fixtures and collect migration evidence for every changed program.
- Data updates can alter results. Pin snapshots and review changes independently from code generation.
- New navigation can strand readers. Test old bookmarks, search and return paths on desktop and mobile.
- Evidence can drift. Bind every published result to the tested source, compiler, inputs and renderer.

## Migration Plan

First reproduce the published defects and establish the alpha.7 compatibility inventory.
Repair table parsing independently. Deliver language changes with editor and runtime tests before documenting them as available.
Generate the portal from verified lessons. Test complete beginner journeys and reject unsupported visuals.
Rehearse alpha.8 locally with existing gates. Keep source, generated site, assets and reports tied to one commit.
If a candidate fails, keep alpha.7 public. Publication or rollback needs separate authorization.

## Decisions confirmed during review

Apply TypeScript's index compatibility rules, including named fields. Use host time first and query NTP only when configured.

## Implementation contracts for the expanded release

The [review](review.md) identifies concrete failures. The [research notes](research.md) identify comparison implementations and algorithms.
The [work register](tasks.md) defines individual operations and their acceptance checks.
All added names describe proposed interfaces until their reference cases pass.

### 8. Separate portability from hardware claims

Publish separate states for source verification, object emission, final link, emulation, device execution and timed device execution.
Keep per-target entries for Linux x86-64, Linux Arm64, macOS Arm64 and Windows x86-64.
Test CLI, grep, jq, shared library loading and offline installation on each real OS.
Cross-builds alone establish artifact format. Never infer successful execution or installation.
Keep other existing cross targets in regression coverage without upgrading their advertised status.

Use the board files in `boards/` for the seven MCU presets.
Generate startup and linker inputs from reviewed board data. Audit vector placement, reset, initialized memory and unresolved symbols.
The linker map must account for flash, static RAM, stack reserve, fixed slab, output and telemetry.
Sizes include alignment. Reject oversized images before producing usable output. Keep previous valid artifacts.
A compile-only example must say so. A physical receipt needs board revision, firmware digest, reset and serial output.
Keep physical flashing separate from ordinary builds and local tests.

### 9. Use one numerical contract with explicit dispatch

The compiler owns operation names, signatures, dtype rules and target support.
Lower a typed operation into PIR with shape, strides, mutability, memory space and effect information.
Keep the VM reference, generated portable C and optional acceleration under the same test inventory.
Use `prpl-backend-llvm` for instruction specialization and `prpl-backend-gpu` for verified kernel lowering.
Avoid mandatory Python, GPU SDK or desktop dependencies in portable binaries.
Keep scalar support for supported MCU operations with caller-supplied fixed workspace. Reject host-only algorithms at compile time.

| Target | Planned execution | Evidence needed |
| --- | --- | --- |
| Hosted CPU | VM reference, C11 native, LLVM optimized | Separate correctness, instruction inspection and matched timings |
| Browser | WASM interpreter, supported compiled kernels, WebGPU where available | Record actual route, copied bytes and page growth |
| MCU | Fixed-size numeric loops, filtering and telemetry | Link map, bounds, emulator where available and independent physical trace |
| NVIDIA | CUDA Driver module with compatible PTX and optional cuBLAS | Driver, device, compute capability, compiler, launch and checked result |
| AMD | HIP source from verified PIR, target-specific code object and optional rocBLAS | ROCm version, device architecture, load, launch and checked result |

Start with affine integer, SAXPY and binary vector updates. Match element width and launch dimensions across providers.
Reject incompatible precision or missing hardware on explicit device selection. Automatic selection records its actual provider and fallback reason.
Expose device enumeration, allocation, upload, dispatch, synchronization, download and deterministic release separately.
Bound queue depth and byte reservations. Keep host owners alive until the last dependent event completes.
Use a small native adapter for each driver. Keep unsafe driver interfaces outside the safe Rust compiler.
Cache by kernel digest, precision, compiler, driver and architecture. Invalidate incompatible artifacts.
Record compilation, transfer, queue wait and execution separately. Synchronize before timing completion.
Use device events for kernel time and host wall time for the complete operation.
Never label software Vulkan, CPU fallback, a generated file or an emulated run as physical GPU execution.

### 10. Standard data layout and ownership

Represent a dense array by an owner, byte offset, element type, shape, signed strides, device and mutability.
Start with Boolean, signed and unsigned 8/16/32/64-bit integers, f32, f64 and complex FFT values.
Preserve existing list semantics. Explicit conversions report sharing or copying.
Check address range, alignment, shape products and negative strides before constructing a view.
Borrow immutable views by default. Allow mutation only through unique writable views. Reject overlapping writes.
Broadcast by aligning trailing axes. A dimension of one can expand with zero stride.
Preserve declared reduction order in deterministic mode. Reject implicit lossy mixed-type conversions.
Freeze each operation's domain, units, output type, precision, NaN and empty-input rules before optimization.
Compare exact cases bitwise, including signed zeros where specified. Keep portable deterministic guarantees.
For approximate algorithms, record absolute and relative tolerances, condition limits and residual checks before measuring.
Do not change tolerances after a failure. Compare against analytic answers and independent numerical references.
Use preallocated workspace where possible. Avoid nested worker pools and uncontrolled library threading under cap.

Use a versioned C descriptor for strided buffers, length-delimited UTF-8 and foreign errors.
A borrow pins its owner. A transfer moves the release responsibility exactly once.
Expose Arrow validity, offsets and lifecycle through the C Data interface. Parquet decoding can materialize columns.
Use DLPack for supported tensors with explicit stream dependencies. Reject copy-free requests when conversion needs storage.
Test address identity, release count, ownership transfer, delayed completion and post-error reuse separately.

### 11. Deliver a complete data workflow

Create typed nullable columns with a row count, schema and explicit row labels.
Use stable input order for ties. Preserve missingness separately from floating NaN and explicit empty text.
Group using typed keys and mergeable aggregates. Bound materialization and report spill behavior before returning results.
Define positional selection, label alignment, duplicate keys and null joins separately.
Run each plot from figure data and axes through a backend-neutral scene to SVG, PNG and browser output.
Store source coordinates, scales, units and an accessible data table. Compare geometry before comparing pixels.

Use the existing station workload as the first combined example.
Read quoted CSV, validate rows, join station metadata, group by station and calculate rolling temperature.
Convert a selected column into an array, filter it, estimate a dominant frequency and fit a trend.
Plot the samples, fit and residuals. Export a figure and Parquet data. Read the file back and verify row identity.
Exercise malformed input, gaps and failed fits. Compare intermediate values and final geometry with independent fixtures.
Use one executable operation per checklist entry. Each includes implementation, independent tests and a generated usage example.
Do not claim compatibility with every upstream overload or default.

### 12. Extend the existing tokenizer in place

Keep `examples/bpe_tokenizer/core`, `ffi`, Python bindings, `std/bpe` and the C runtime aligned.
Use the checked-in model as profile one. Add a pinned byte-level GPT-2 reference and a reviewed multilingual BPE fixture.
Accept only declared combinations of normalization, split, byte mapping, merge ordering, special tokens, postprocessing and decoding.
Fail unsupported pipeline stages at load time with the stage path. Swap a model only after complete validation.
Use immutable model handles with bounded caches, explicit close and deterministic concurrent readers.
Use byte buffers and offsets for batches. Keep legacy entry points for their representable inputs.
Streaming must preserve unfinished UTF-8, pretoken boundaries and pending merges across chunks.
Store normalized and original offsets separately. Return bytes for incomplete byte sequences and errors for invalid text decoding.
Pin tie-breaking, trainer corpus order and model serialization. Reopen trained artifacts in an independent implementation.
Measure load, training, cold and warm encode, decode, flat output and foreign materialization separately.
Compare identical model pipelines and corpora. Different vocabularies belong in separate workload reports.

### 13. Optimize the measured service path

Use one route identity for matching, parameter extraction and read admission. Preserve write isolation and bounded admission.
Use incremental buffered parsing across fragmented requests. Measure lock hold time and outstanding upstream requests.
Separate connection acquisition, response buffering, queue delay, handler work and client time.
Measure idle clients, slow consumers, ordinary traffic and concurrent upstream loss independently.
Account for owner bytes, retained cache, worker scratch, mappings and process RSS as different quantities.
Measure cache size per worker before changing it. Compare shared immutable regex programs with bounded lazy storage.
Remove per-row splitting and temporary strings only where the validation and error paths remain equivalent.
Keep [beta performance targets](../deliver-prpl-beta/tasks.md) and original workloads intact. Track failure independently from correctness.

### 14. Make the design system a consumer of PRPL

Generate PRPL and CSS roles from the same token inputs. Keep state transitions in PRPL.
Render actual Web controls and terminal views with the same model. Keep generated source visible in a separate pane.
Use the control, settings and reset screens to verify focus, validation, cancellation, announcement and recovery.
Use real components in the portal, IDE and Performance Lab. Show latency, memory and rendered results from matching captures.
Preserve existing desktop, mobile and embedded source previews with explicit evidence labels.
Only display GPU agreement after a real readback. A missing result shows its reason.
Measure startup, input-to-paint and retained memory with a fixed interaction replay.

### 15. Bound unknowns before committing to a provider

Resolve data licenses, toolchains, numerical error policies, ABI versions and available devices before dependent work.
An unavailable host leaves its native, installation and timing checks open. An unsupported provider needs an explicit diagnostic.
Record unexpected dependencies as new blocking tasks with a reproducer and owner before expanding a work item.
Keep candidate evidence in the change. Reopen stale results after relevant compiler, fixture, model, provider or toolchain changes.

### 16. Make math native by default

Extend existing builtins through a shared `std/math` catalog. Keep existing scalar calls, radians, units and Decimal semantics intact.
Use the same scalar contract for array elements and fused kernels. Avoid boxing, interpreter callbacks and temporary arrays in native loops.
Build portable implementations with the toolchain. Link only reachable functions and report any system library dependencies.
Keep vendor libraries optional. Each provider declares its operations, target triple, minimum instruction set, precision and workspace.
Use compiler-owned operation IDs throughout checking and lowering. A namespace prefix alone cannot authorize a GPU call.

| Target | First acceptance case | Further evidence |
| --- | --- | --- |
| Four hosted CPU targets | All §35 scalar cases and §22 elementwise forms, f32 and f64 | No interpreter or SDK during execution. Compare VM, native and optimized results. |
| Browser | WASM scalar math, then SIMD128 on compatible engines | Distinguish imported host functions from compiled WASM. Test unsupported GPU precision. |
| Seven MCU presets | Fixed-size integer clamps and dot products. Check f32 square root and absolute value against the board budget. | Record software and hardware float separately. Reject unavailable operations before linking. |
| CUDA and HIP | f32 absolute value, square root, sine, cosine, exponential, logarithm and fused multiply-add | Qualify f64 separately on capable devices. Test vector tails and host transfer limits. |
| WebGPU and Vulkan | f32 elementwise operations on eligible adapters | Check each adapter and distinguish software execution. |

Freeze each function's rounding, range reduction, exceptional values, units and accuracy before comparing throughput.
For new binary operations, preserve declared operand order. Never silently narrow f64 to f32 or convert Decimal to binary float.
Use round-to-nearest ties-to-even for reference fixtures. Check signed zero, infinity, subnormal handling and NaN classification separately.
For new square root and fused multiply-add, compare correctly rounded results. Test fusion with a case where separate rounding differs.
For new elementary transcendental functions, start with a two-ULP maximum against a high-precision reference on finite normal test results.
Use a separately declared absolute bound near zero. A sampled result establishes only the tested domain.
Keep stricter existing contracts. Reject incompatible fast-math and flush-to-zero modes when deterministic semantics apply.

### 17. Use one budget across CPUs and devices

Start on a single host. Multiple hosts and arbitrary distributed side effects need separate protocols.
Intersect the process CPU allowance, runtime worker limit and active cap. Charge nested BLAS workers to that same limit.
Discover cores, shared caches, sockets and memory nodes separately. Use local first-touch allocation where supported.
Prefer local queues and steal remote work only when measured wait justifies the transfer.
Never change system affinity settings. Keep a portable path for hosts without locality information.

Identify GPU devices by provider and stable hardware identity. Resolve visible ordinals at launch.
Expose explicit device lists and automatic placement with a trace of actual devices, chunk boundaries and transfer routes.
Reserve inputs, outputs, scratch and staging bytes per device before launch. Apply backpressure to full queues.
Begin with independent SAXPY ranges, matrix row blocks, batched transforms and fixed-order reduction chunks.
For seven outputs split at index four, workers own [0,4) and [4,7). Neither can publish the other's elements.
Keep reduction leaves and merge order independent of worker count. Combine partials in the declared accumulator precision.

Probe direct transfers separately in each direction. Stage through bounded host buffers between CUDA and HIP.
Synchronize producers before consumers and consumers before release. Never exchange raw driver pointers between providers.
Explicit selection reports a failed device. Keep staged output private until all dependencies finish.
Automatic replay needs a pure operation, still-valid inputs and enough budget. Fail side-effecting operations without replay.
Compare CPU only, one GPU, multiple GPUs and heterogeneous execution with both resident and host inputs.
Report end-to-end speedup over the fastest eligible single device, including setup and final synchronization.

### 18. Specialize only measured hot loops

Start with portable checked code. Compare optimized compiler output, target intrinsics and tuned native libraries on the same contract.
Allow handwritten assembly for a measured bottleneck, starting with packed signed-byte dot products and dense matrix tiles.
Keep assembly in separate target objects with narrow C interfaces. Preserve strict C11 and the compiler's ban on unsafe Rust.
Resolve ISA, OS state, ABI, alignment, shape and bounds before entry. Keep a baseline object free of optional instructions.
Share kernels where the ISA and ABI permit. Check Linux x86-64, Windows x64, Linux Arm64 and Apple Arm64 independently.
Inspect GPU machine code and compare vendor primitives before maintaining a specialized device kernel.
WASM uses its own instruction set. MCU code must also justify flash, stack, cycle count and interrupt latency.

Proposed assembly threshold is a 10% median speedup over the fastest qualifying alternative in the selected size range.
Use ten randomized pairs with a positive lower 95% confidence bound on paired improvement. Keep every sample.
Check end-to-end benefit, binary growth and workspace before enabling dispatch. Route losing size ranges to the faster verified implementation.
Check callee-saved registers, stack alignment, unwind behavior, floating control state and clobbers in native harnesses.
Use guarded allocations against overreads and overwrites. Instrumented wrappers alone cannot establish assembly memory safety.
An ineligible candidate stays disabled. Keep the comparison receipt even if no handwritten assembly ships.

### 19. Qualify integrated projects through their actual consumers

Use the [five project walkthroughs](projects.md) as the design for §40–44 in the [register](tasks.md).
Keep §39 as the final qualification group, including those later numbered tasks.
Each project owns a native entry point, a small offline input, a full workload and a traceable performance report.
Expose the projects from Examples and Performance. Keep the agreed homepage hero and five existing demos.
Use shared PRPL libraries for session state, transaction processing, scientific transforms, route policies and peripheral access.
Keep OS-specific terminal, device and metric calls behind narrow native adapters.
A script can prepare an independent fixture or drive a comparison. The shipped workflow must run without a Python interpreter.
Treat device access, source rights and live provider configuration as independent prerequisites. Preserve missing evidence explicitly.

### 20. Separate silicon capability from connected peripherals

Extend §44 with [§45](tasks.md). Keep board declarations in prpl-config and portable protocol operations in runtime/embedded.
Board validation checks controller class and signal ownership. Separate driver tests must establish routing, clocking and electrical support.
Keep direct CAN distinct from an SPI controller. Either needs an appropriate bus interface for physical use.
Only a programmable USB controller can serve general device classes. Fixed serial and debug interfaces have their own role.

| Silicon | Integrated CAN | USB controller scope | Reference |
| --- | --- | --- | --- |
| ESP32-C3 and ESP32-C6 | Classic TWAI | Serial/JTAG | [C3](https://docs.espressif.com/projects/esp-idf/en/latest/esp32c3/api-reference/peripherals/twai.html) and [C6](https://docs.espressif.com/projects/esp-idf/en/stable/esp32c6/api-reference/peripherals/twai.html) |
| ESP32-C61 | No integrated CAN advertised | Serial/JTAG | [Datasheet](https://documentation.espressif.com/esp32-c61_datasheet_en.pdf) and [SDK capabilities](https://github.com/espressif/esp-idf/blob/master/components/soc/esp32c61/include/soc/soc_caps.h) |
| STM32F446RE | Classic | Host and device | [ST](https://www.st.com/en/microcontrollers-microprocessors/stm32f446re.html) |
| STM32H743ZI | Classic and FD | Host and device | [ST](https://www.st.com/resource/en/datasheet/stm32h743zi.pdf) |
| RP2040 | No dedicated controller | Host and device | [Raspberry Pi](https://www.raspberrypi.com/products/rp2040/specifications/) |
| CH32V003 | No integrated CAN advertised | No integrated USB advertised | [WCH](https://www.wch-ic.com/products/CH32V003) |
| CH32V307 | Classic | Host and device | [WCH](https://www.wch-ic.com/products/CH32V307.html) |

Use [CAN frame semantics](https://docs.kernel.org/networking/can.html) and [USB transfer semantics](https://docs.kernel.org/driver-api/usb/gadget.html) for independent fixtures.
Test device, host and role switching independently. Report the external transceiver, PHY, power control and clock requirements.
Keep interrupt, DMA, storage, analog, audio, radio and display support per target. Never enable a driver from its name alone.
The C61 shares an instruction set with C6. Preserve separate MCU identities when selecting a board.

### 21. Preserve observable behavior when optimizing

Apply the [optimization decisions](optimizations.md) and [resolution register](resolution.md) to each execution path.
Classify effects in PIR before reuse, preserve error locations and defer invariant work until its first dynamic execution.
Keep layout and ownership decisions separate from the shared cost of a language value. Recheck budgets after storage changes.

### 22. Check declarations, calls and results before lowering

Follow the [type review](types-review.md). Resolve catalog signatures and generic substitutions through the same rules as user declarations. Keep declared types separate from path-local refinements and invalidate affected paths at writes and control-flow joins. Retain the source identity across package linking. Make diagnostics, lowering and backend validation consume the same types. Use the existing error catalog and keep an independent runtime guard for unchecked inputs.

### 23. Separate production imports, test imports and recursion

Apply the [cycle review](cycles.md) across the loader, source diagnostics, checker, PIR and consumers. Keep test roots separate. Reject nonproductive type and validation paths before code generation. Use a distinct graph of calls when proving effects and bounded stack use.

### 24. Make the evidence reproducible

Use the [combined review](combined-review.md) to order acceptance. Read package settings through the configuration owner. Carry effective grants and declaration visibility alongside source identity before running a program. Reuse this check across CLI, editor and browser inputs. A package graph can have several incoming restrictions on a shared dependency.

Use a single test plan to enumerate and label cases. Record which engine actually executed each body. Attribute coverage to the original source. Check assumptions and remaining loop paths separately from counterexamples. Retain the distinction between an unknown result, a bounded result and a complete proof.

Keep structured logging fields separate from application data. Carry trace identity per request, finish spans during unwind and specify the stream and export representations independently. Compare formatted source before replacement and test data conversions against independent bytes and values.
