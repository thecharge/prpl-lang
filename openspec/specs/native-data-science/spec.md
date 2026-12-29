# Specification: Native Data Science

## Purpose

Define the native data science requirements for PRPL.

## Requirements

### Requirement: Native array operations
The toolchain SHALL provide the array operations in the alpha.8 register without a Python runtime dependency.

#### Scenario: Views and broadcasting
- **WHEN** a caller transposes a matrix, reverses a slice and broadcasts a compatible row
- **THEN** values match the independent fixture and every view reports its shape, stride and sharing state
- **AND** incompatible shapes, address overflow and overlapping writes fail before mutation

#### Scenario: Numerical edge cases
- **WHEN** an operation encounters empty axes, signed zeros, nonfinite values or integer overflow
- **THEN** its result or diagnostic matches the frozen dtype and precision contract on each supported target
- **AND** unsupported targets reject the operation at its source

### Requirement: Labeled data
Frames SHALL support the registered pandas counterparts with explicit schema, row labels, ordering and null behavior.

#### Scenario: Transform data
- **WHEN** a reader filters a nullable column and joins repeated keys before grouping
- **THEN** labels, counts, null positions and output order match the independent expected frame
- **AND** a failed cast identifies its row and column without modifying the input

#### Scenario: Bound a stream
- **WHEN** a group or window crosses the input batch boundary
- **THEN** changing the batch size preserves output and bounded memory behavior
- **AND** a denied spill produces an actionable error and releasing the batch restores capacity

### Requirement: Scientific algorithms
Each registered numerical operation SHALL have an independent reference, convergence contract and declared workspace behavior.

#### Scenario: Verify a solution
- **WHEN** a caller solves an ill-conditioned system, fits data or estimates an integral
- **THEN** the result meets its predeclared residual or error bound and reports applicable iteration counts
- **AND** singularity or exhausted work produces an explicit diagnostic

#### Scenario: Select a faster kernel
- **WHEN** a new implementation competes against the portable reference
- **THEN** the comparison includes setup, working memory and complete execution under equivalent precision and thread limits
- **AND** an inaccurate or slower candidate cannot replace the baseline for that workload

### Requirement: Plotting and complete analysis
PRPL SHALL render plots from typed arrays and frames with readable labels, data access and reproducible export.

#### Scenario: Create a figure
- **WHEN** a station analysis renders samples, fitted trend and residuals
- **THEN** the exported SVG, PNG and interactive rendering share axis domains, marks and labels
- **AND** missing values break lines and the accompanying table exposes the original points

#### Scenario: Replay without Python
- **WHEN** a fresh native installation executes the complete station analysis
- **THEN** validated input, group totals, numerical results and saved artifacts match the independent fixtures
- **AND** a malformed row and nonconvergent fit each have a reproducible repair
