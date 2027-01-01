## ADDED Requirements

### Requirement: Provider-scoped credential isolation and credentialed HTTP refusal
`examples/titan_cli/` and `examples/tasks_api/` SHALL bind credentials strictly to their declared provider and approved origin, refuse credentialed plaintext `http://` transport, reject missing explicit secrets outside disposable demos (`X19`), redact all credentials from traces/logs, and pass independent wire-capture tests over an inert transport with dummy credentials across every provider and override combination (`R03`).

#### Scenario: Wrong provider override or plaintext HTTP with credentials fails safely
- **WHEN** Titan CLI or Tasks API is invoked with a mismatched provider override, plaintext `http://` endpoint + credential, or missing explicit token
- **THEN** the tool refuses transmission fail-closed with zero credential leakage in stdout, stderr, or wire capture

### Requirement: Real host-probe OTA verification and rollback
`crates/prpl-cli/src/commands_update.rs` and `crates/prpl-query/src/unified_analyzer/ota_safety.rs` (`R04`) SHALL separate `inspect`, `verify`, and `install`, replace hardcoded default host probes (`slot A`, constant ABI, empty capability set) with real host inventory and post-install health checks, reject tampered updates or missing trust keys, and prove rollback on a disposable host root.

#### Scenario: Tampered update artifact fails verification and failed health check triggers rollback
- **WHEN** `prpl update verify` receives a tampered archive or a disposable host update fails post-install health checks
- **THEN** tampered verification exits non-zero before install and the disposable host rolls back cleanly to the working prior slot

### Requirement: Live static-musl empty-PATH TLS handshake and deterministic tool boundaries
Static-musl TLS tests (`crates/prpl-backend-c11/tests/tls_target.rs`, `X26`) SHALL build and execute the real static-musl binary under `PATH=""` against a local TLS peer (never silently skipping or substituting the dynamic target); `examples/titan_cli/` MCP tool checks (`X09`) SHALL behave identically whether `prpl` is invoked from `target/release/prpl` or `PATH` with cancellation enforced; regex hardening tests (`X15`) SHALL share the production include sequence; process spawning tests (`R16`) SHALL use scoped RAII cleanup; and offline SBOM/license/advisory checks SHALL record vulnerability database age aligned with NIST SSDF SP 800-218 (`security.md`, `sbom.json`, `handshake.log`).

#### Scenario: Static-musl binary completes local TLS handshake with empty PATH
- **WHEN** the static-musl TLS test executes with `PATH=""` against a valid local TLS server and an invalid-certificate peer
- **THEN** the valid peer handshake succeeds, the invalid peer fails closed, and the receipt records the exact static-musl target and offline advisory DB timestamp
