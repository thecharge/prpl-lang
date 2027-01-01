## ADDED Requirements

### Requirement: Reproducible candidate sealing and full audit reconciliation
Every production qualification run SHALL bind clean source commit, lockfile, tool versions, build flags, host triple, target triple, and compiler SHA-256 digest into `candidate.json`, and reconcile all 217 historical `AUDIT-TASKS.csv` rows and 62 `FINDINGS.csv` rows (`R01`–`R30`, `X01`–`X32`) into `reconciliation.csv` with explicit dispositions for changed Task `5.1` and reopened Tasks `14.2` and `14.3`. A dirty working tree or mismatched binary digest SHALL NOT inherit any cached or prior qualification result.

#### Scenario: Dirty binary or mismatched compiler digest is rejected from inheriting receipts
- **WHEN** a qualification harness evaluates a binary whose SHA-256 or source commit differs from `candidate.json` (or was built from a dirty tree)
- **THEN** the harness rejects receipt reuse fail-closed with a non-zero exit code and logs the exact digest mismatch

### Requirement: Pre-resolved fail-closed test selectors and worker exit integrity
All test harnesses (`Taskfile.yml`, `tests/hooks/`, `scripts/verify_fuzz_smoke.sh`, `scripts/verify_embedded_qemu.sh`, cross-target TLS and QEMU runners) SHALL resolve test selectors to concrete binaries and case IDs into `selectors.json` before execution, record expected vs actual counts, skips, and every individual worker exit code, and unify the release gate command across `Taskfile.yml` and project skills. Zero matching tests, a missing static-musl runner, a timeout, or an early failed worker followed by a passing worker SHALL each fail the suite non-zero.

#### Scenario: Zero-hit selector, missing musl runner, or early failed worker blocks pass
- **WHEN** a Cargo/Python/shell test invocation matches 0 test cases, skips the static-musl TLS handshake due to a missing runner, times out, or has worker 1 fail while worker 2 exits 0
- **THEN** the harness exits non-zero, records the failure in `negative.log`, and never marks the gate or receipt as passed

### Requirement: Honest unknown coverage representation and starter runbook verification
Native and VM coverage consumers SHALL represent zero executed lines (`covered_lines == 0 && total_lines == 0`) as `null` / unknown rather than `100%`, and a freshly initialized `prpl init` package SHALL pass the complete documented `site/setup.txt` verification sequence end-to-end.

#### Scenario: Zero executed lines report null coverage and fresh starter passes setup runbook
- **WHEN** a coverage run records 0 executable lines or a clean `prpl init` starter executes the `setup.txt` sequence
- **THEN** JSON coverage reports `percent: null` across all summary consumers and the starter completes `sig`, `fmt`, `check`, `test`, `prove`, and `sec` with exit code 0
