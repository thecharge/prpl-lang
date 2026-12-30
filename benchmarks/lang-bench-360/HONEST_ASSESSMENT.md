# Reading the language comparison

The [measurements](RESULTS_TABLE.md) cover six workloads on one machine.
The recommendations below are editorial views.
The suite does not measure ecosystem size, service uptime or error recovery.

## Assurance

| Level | Strong candidates | Practical limit |
|---|---|---|
| L1 tests | Rust, Blood and PRPL provide test commands. | This suite executes standalone binaries against shared reference cases. |
| L2 runtime checks | Rust and C support more fuzzing and sanitizer workflows. Blood provides integrated checks. | Timing builds exclude dedicated sanitizer runs. |
| L3 contracts | PRPL has capabilities and memory limits. Blood has typed effects. C3 supports contracts. | Each feature covers specific failures. Review the selected release flags and unchecked operations. |
| L4 proofs | PRPL checks the W3 transfer helpers. | Only PRPL has a proof result here. The proof excludes the full ledger and generated executable. |

## Development and deployment

The [charts](VISUALIZATIONS/report.html) combine measured timings with subjective ratings.
Human review still matters for compiler flags, shared state and failure handling.
Agent effort estimates come from historical notes. They cannot establish a current automation success rate.

| Language | Where it fits | Human and agent review | Before deployment |
|---|---|---|---|
| C | Native libraries, small tools and vector kernels | Familiar interfaces make integration direct. Review pointer arithmetic, integer limits and ownership by hand. | Add sanitizers, fuzz inputs and monitor memory use. |
| Rust | Long-lived services with mature dependencies | Borrow checking gives useful compiler feedback. Ownership choices affect design and review time. | Review unsafe boundaries, build duration, binary size and tracing needs. |
| Zig | Small native tools with explicit allocators | Visible allocation paths simplify review. Library changes can disrupt generated code. | Pin the toolchain and test each intended target. |
| C3 | Teams extending C libraries with contracts | Contracts clarify intended use. Review which checks remain active in optimized builds. | Check bindings and package support before adoption. |
| Odin | Data-oriented tools and simulations | Layout and allocation choices are visible. Reviewers must check pointer lifetimes. | Pin development versions and verify profiling and deployment tooling. |
| PRPL | Memory-limited pipelines and small kernels with explicit requirements | Capability manifests and proof blocks help reviewers inspect intent. Some functions need to be smaller to compile. | Check alpha dependencies, backend parity, error paths and observability with real inputs. |
| Blood | Internal prototypes exploring effects and ownership | Explicit effects make failure handling visible. Compiler guidance helps with unfamiliar syntax. | Confirm dependency support, profiling and operational recovery on a real service. |

## Choosing between implementations

For W1, compare throughput alongside peak RSS and the parser's schema assumptions.
Memory mapped input can increase RSS even when the kernel could reclaim its pages.
For W3, separate transaction speed from the transfer helper proof.
For W4, choose a sharing model before comparing times. Private partitions cannot model shared hot keys.
For W5, check launch variation, linked dependencies and stripped size together.
For W6, inspect integer widths, memory use and core count alongside throughput.
