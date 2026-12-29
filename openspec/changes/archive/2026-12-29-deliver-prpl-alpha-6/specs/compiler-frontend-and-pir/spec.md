## ADDED Requirements

### Requirement: Mutable reassignment and pre-bundle security checking across all CLI commands
`prpl-check` SHALL reject invalid mutable reassignments (including compound `+=`/`-=` type and physical unit mismatches) and SHALL enforce package private visibility (`E002`), capabilities (`E015`), and taint (`E016`) before bundling/caching across all CLI commands (`check`, `sec`, `run --vm`, `run`, `test`, `build`, `lsp`).

#### Scenario: Invalid mutable unit reassignment rejected statically
- **WHEN** a program binds `mut d: float<m> = 1.0<m>` and executes `d += 2.0<s>`
- **THEN** `prpl check`, `prpl run`, and `prpl build` all reject the program with `E012` before code generation
