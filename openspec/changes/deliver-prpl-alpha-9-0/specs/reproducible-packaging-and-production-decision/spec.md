## ADDED Requirements

### Requirement: Double clean-root reproducible builds and disposable install/upgrade/rollback drills
Packaging qualification (`P17`) SHALL execute two independent clean builds from isolated source roots with object and build caches disabled (`R12`, `R30`) and zero developer-specific paths (`R23`), verifying byte-for-byte archive equality (`checksums`, `provenance.json`, `install.log`), binding manifests, dependencies, and browser WASM assets to the exact same candidate, emitting SLSA v1.2 provenance traceability fields (explicitly documenting that local manifests alone confer no hosted SLSA Build Level), and testing unpack, install, run, upgrade, and rollback in disposable roots. Swapped archives, missing licenses, stale WASM, or mismatched versions SHALL fail closed.

#### Scenario: Two isolated clean builds match byte-for-byte and rollback restores prior working install
- **WHEN** two clean builds run from distinct roots with cold caches and an install-upgrade-rollback drill runs in a disposable root
- **THEN** both builds produce identical SHA-256 checksums, tampered/swapped archives fail verification, and rollback restores the prior working compiler cleanly

### Requirement: Unified human-authorized release governance and independent production decision
Release instructions across `AGENTS.md`, `docs/dev/WORKFLOW.md`, and `scripts/release_pipeline.py` SHALL define one consistent release authority requiring explicit human authorization before enabling GitHub Actions, pushing tags, or opening upstream PRs (`R21`), with zero safeguard-bypass flags (`R29`). Production sign-off (`P18`, `decision.md`, `signed-off matrix`) SHALL replay every mandatory local `Taskfile.yml` gate and repository policy on the clean locked candidate, verify zero mandatory halts, zero unreviewed exclusions, and zero stale receipts, complete a second-operator install and rollback reproduction drill, and explicitly block any claim broader than evidenced targets.

#### Scenario: Independent replay verifies all mandatory gates and blocks unverified target claims
- **WHEN** an independent reviewer replays all mandatory local gates and policies on the locked candidate and a second operator reproduces installation and rollback
- **THEN** `decision.md` records the exact evidenced target scope, residual risks, and maintenance owner while blocking any unevidenced claim
