## ADDED Requirements

### Requirement: Beta `std/http` TLS and `std/db` live SQL drivers in standard library
`crates/prpl-stdlib` SHALL expose complete typed signatures, capability requirements (`net = true`, `db = true`), and taint metadata for `http.post`, `http.put`, `http.delete`, `http.request`, `http.serve_tls`, `db.open`, `db.close`, `db.exec`, `db.begin`, `db.commit`, and `db.rollback` across VM and native C11, while rejecting unsupported IO statically on `no_std` embedded profiles.

#### Scenario: Missing `db` capability rejected statically on `db.open`
- **WHEN** a Level 2 or Level 3 package calls `db.open("sqlite://:memory:")` without `[capabilities] db = true` in `pkg.toml`
- **THEN** `prpl check` SHALL reject the build with `E015`.

### Requirement: Static `sndv.xyz` registry resolution in `prpl-pkg`
`prpl-pkg` SHALL support resolving package names and SemVer ranges against static JSON/NDJSON indexes hosted at `https://prpl.sndv.xyz/registry/` with SHA-256 verification, offline cache reuse, and lockfile pinning.

#### Scenario: Offline cache satisfies previously locked `sndv.xyz` registry dependency
- **WHEN** `prpl build --offline` runs after `prpl lock` fetched a package from `https://prpl.sndv.xyz/registry/`
- **THEN** `prpl-pkg` resolves the package from `.prpl-cache/` with zero network calls and verifies its exact SHA-256 digest.
