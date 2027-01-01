## ADDED Requirements

### Requirement: Independent standard library semantic and effect oracles
Every supported `std/*` callable SHALL have representative, boundary, and invalid test cases verified against independent expected outcomes (`oracles.csv`, `effects.log`) covering return values, error/fault diagnostics, byte output, and external effects (loopback HTTP responses, database commits verified through a separate reader, and database rollback after errors). Differential agreement between two buggy engines SHALL NOT mask a defect.

#### Scenario: Shared wrong value, disconnected service, or no-op write is caught by oracle
- **WHEN** both VM engines return the same wrong value, a loopback HTTP endpoint is disconnected, or a database write silently no-ops without committing
- **THEN** the independent oracle assertion fails immediately with expected vs actual evidence

### Requirement: Complete host compiler execution matrix under sanitizers and cold cache
Every required host `(callable, target)` row SHALL compile and execute across `vm-tree`, `vm-slab`, `c11-o0`, `c11-o3`, `llvm`, and `cranelift` (closing the historical 23/831 Cranelift gap) with sensitive workloads repeated under ASan/UBSan/LSan and a cold object cache (`host-runs.jsonl`, `sanitizer.log`), and malformed string escapes (`R14`) SHALL emit an explicit span diagnostic across literals, interpolation, formatting, and the IDE.

#### Scenario: Host matrix executes real binaries with zero sanitizer faults or trap divergences
- **WHEN** the host compiler matrix runs across all 6 host backend/optimization configurations
- **THEN** every required row executes a compiled binary or VM run matching the oracle with 0 sanitizer faults, 0 unhandled timeouts, and 0 exit-code or trap divergences

### Requirement: Freestanding embedded compile-link-execute firmware verification
`crates/prpl-cli/tests/stdlib_parity/harness.rs` SHALL replace emission-only embedded checks with full object compilation, linking, and declared-executor execution (`embedded.csv`, link maps, execution traces). All 6 historically failing embedded batches (`fabsf`, `strcspn`, compression, UI, inference, PQC, and unsupported statistics) SHALL be isolated and resolved in their owning backend or pre-C diagnostic; unsupported imports SHALL fail before C emission; vendor board TOML schemas (`X04`) and conservative external-routine stack bounds (`X05`) SHALL be verified; and simulator vs physical hardware results SHALL remain strictly separated with zero unauthorized device writes.

#### Scenario: Embedded fixture compiles, links, and executes on declared simulator and bad imports fail pre-C
- **WHEN** freestanding stdlib fixtures run through the embedded harness
- **THEN** every supported case produces a linked ELF/object with link map and matching execution trace, and any unsupported embedded import fails with a compile diagnostic before C emission

### Requirement: Distinct WASI, browser, and WASM-lite execution with bound provenance
WASI, browser WASM, and WASM-lite targets SHALL be executed separately (`wasm-runs.jsonl`, `lessons.csv`), closing WASI callable gaps from the catalog, fixing the browser WASM HTTP Services trap (`R02`), verifying same-commit WASM binary provenance across `web/pkg/` and `site/ide/pkg/` (`R01`), and passing all 21 historical direct links plus all current book-to-IDE journeys. Magic-byte-only checks, traps, or stale modules SHALL fail closed.

#### Scenario: Browser HTTP lesson and all 21 direct links execute with matching candidate WASM digest
- **WHEN** browser and WASI suites execute all lessons via both direct URL and book-to-IDE flows
- **THEN** every lesson returns its expected output or documented unsupported diagnostic with zero traps and verified candidate WASM hash

### Requirement: Real execution evidence for specialized targets
GPU, FPGA, mobile, cluster, and foreign cross-platform targets SHALL record distinct execution evidence (`targets.csv`, per-target logs): GPU known-answer kernels verifying output digests (`X27`, rejecting availability-only parity), FPGA signed RTL simulation plus formal proof with a failing faulty-controller control (`X01`, `X02`), mobile NDK/Xcode build-install-launch on supported hosts (`X03`), and foreign QEMU cross-execution. Unavailable physical equipment SHALL be explicitly logged as `BLOCKED` with an owner rather than marked passed.

#### Scenario: Mismatched GPU kernel output or missing hardware cannot pass as verified parity
- **WHEN** a GPU kernel produces a mismatched output digest, an FPGA faulty-controller control is run, or mobile SDK hardware is unavailable
- **THEN** mismatched output fails closed, the faulty FPGA control fails as expected, and unavailable hardware is recorded explicitly as `BLOCKED`
