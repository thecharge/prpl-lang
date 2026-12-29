## ADDED Requirements

### Requirement: Unified sealed incremental release manifest and credential redaction
The release pipeline SHALL seal carried-forward and newly executed incremental receipts into a single signed release manifest proving 100% coverage of `HEAD`, and SHALL enforce automatic redaction of credentials and `env.schema` secrets in `vector_db` logs, telemetry, and diagnostics.

#### Scenario: Secret values are redacted in logs and telemetry
- **WHEN** a service loads a secret via `env.schema` or authenticates a `vector_db` request
- **THEN** structured logs, OpenTelemetry span attributes, and error diagnostics never emit the raw secret value
