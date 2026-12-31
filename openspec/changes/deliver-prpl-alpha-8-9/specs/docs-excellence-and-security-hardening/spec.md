## ADDED Requirements

### Requirement: OCaml-style documentation, interactive Tour, Language Manual, and odoc-grade 65/65 stdlib API reference
PRPL documentation SHALL match the `ocaml.org/docs` / `odoc` / `go.dev/tour` bar:
- a split-pane interactive Tour of PRPL in `site/ide/index.html` with live Browser WASM execution, progressive "Try It" exercises with hidden solutions and automated assertion grading, and "Why PRPL does this" design callouts;
- a formal Language Manual & Specification covering EBNF/GBNF grammar (`prpl.gbnf`), static semantics, memory/ownership model, Level 1/2/3 compliance rules, and a complete `E0xx`/`W0xx`/`F0xx` diagnostic encyclopedia (every code with minimal repro + exact fix);
- `odoc`/`rustdoc`-grade API documentation for all 65 `std/*` modules and all 785 methods including typed signatures, capability requirements, error/fault conditions, Big-O complexity, 8-backend target-support matrices, and runnable `assert(...)` doc-tests.

#### Scenario: Missing method doc, diagnostic code entry, or failing Tour exercise blocks release
- **WHEN** `scripts/verify_docs_excellence.py` audits the Language Manual, diagnostic encyclopedia, Tour exercises, and 65/65 `std/*` (785 methods) API reference
- **THEN** any undocumented method, missing diagnostic code, broken Browser IDE link, sentence `> 20` words, or failing doc-test causes a non-zero exit with exact file/line diagnostics

### Requirement: 100% Language and Agent Skills compliance across all backends and skill domains
PRPL SHALL maintain a machine-verified 100% Language Compliance Matrix covering every syntax form, Level 1/2/3 rule, CLI flag, diagnostic code, and `std/*` method across all 8 backends, AND 100% `agentskills.io` + `llmstxt.org` compliance across all 21 public `docs/skills/*/SKILL.md` and 6 internal `.agents/skills/*/SKILL.md` files (`<= 500` tokens, `<= 20` words/sentence, every snippet executed E2E, full-domain 1B + 3B zero-shot Turn-1 evaluation).

#### Scenario: Full compliance audit passes across all 8 backends and all 27 skills
- **WHEN** `scripts/verify_docs_excellence.py`, `scripts/verify_agent_skills.py`, and `prpl graph gates --strict` run against a release candidate
- **THEN** 100% of language features, 65/65 `std/*` modules (785/785 methods), 21/21 public skills, and 6/6 internal skills pass with zero undocumented flags or unverified skill snippets

### Requirement: Constant-time crypto, OS CSPRNG, FIPS inheritance, Windows parity, and expanded formal proofs
PRPL SHALL implement constant-time AES-256-GCM/GHASH + secret zeroization, in-memory PEM TLS + OS CSPRNG (`getrandom`/`BCryptGenRandom`), binary hardening + `rt_archive.c` memory safety + `@stack_bytes(N)`, `--fips` inheritance, Win32 `std_fs_ops.c` & `toolchain.rs` UNC path handling, and Z3 Proofs `16–25` + CBMC + Quint verification.

#### Scenario: Non-FIPS algorithm rejected under FIPS mode and Win32 std/fs passes natively
- **WHEN** a program uses `ChaCha20-Poly1305` under `PRPL_FIPS=1` or runs `prpl-jq`/`prpl-grep` file operations on Windows
- **THEN** FIPS mode fails closed on non-FIPS algorithms and Windows native `fs.exists`/`read_lines` passes all smoke and parity checks

### Requirement: USG/NSA Dec 30, 2026 Post-Quantum Cryptography and CNSA 2.0 compliance
PRPL SHALL satisfy the USG/NSA Follow-Up Joint Statement on Post-Quantum Cryptography (Dec 30, 2026), CNSA 2.0, NIST FIPS 203/204/205, NIST SP 800-227, NIST SP 800-208, IETF hybrid TLS 1.3 (RFC 10024), and CycloneDX 1.6 CBOM standards:
- `std/pqc` (pure Rust and MIT C11) SHALL implement CNSA 2.0 Category-5 parameter sets (`ML-KEM-1024`, `ML-DSA-87` with FIPS 204 `ctx` domain separation, `SLH-DSA-SHAKE-256f`), SP 800-208 `LMS-SHA256/192` verification, SP 800-227 hybrid KEM combiners (`X25519MLKEM768`, `SecP384r1MLKEM1024`), volatile secret zeroization, and official NIST ACVP KAT verification across VM, C11, and LLVM;
- TLS 1.3 (`http_tls.c` and `std/cert`) SHALL negotiate hybrid/PQC key-exchange groups (`X25519MLKEM768`, `SecP256r1MLKEM768`, `SecP384r1MLKEM1024`, `MLKEM1024`), enforce `TLS1_3_VERSION` minimum under `--profile pqc-cnsa2`, report negotiated KEM groups in `<out>.capabilities.json`, and parse/verify IETF PQC X.509 OIDs (`ML-DSA-65`/`ML-DSA-87`);
- package (`signature.json` `prpl-release-v3`) and release receipt (`scripts/release_receipts.py`) signing SHALL support fail-closed dual-signature hybrid `Ed25519 + ML-DSA-87` plus pure `ML-DSA-87` / SP 800-208 `LMS-SHA256/192` verification to meet the Dec 31, 2027 `Ed25519` disallowance and CNSA 2.0 software-signing timelines;
- `prpl sec --cbom` and release packaging SHALL emit CycloneDX 1.6 CBOMs with `cryptoProperties` inventorying every algorithm, protocol, certificate OID, quantum security category, and USG/NIST deprecation status;
- `--profile pqc-cnsa2` / `--profile pqc-hybrid` (and `[security] crypto_profile` in `pkg.toml`) SHALL statically enforce crypto-agility by failing closed on USG-flagged classical algorithms (`DSA`, deprecated DH groups, pairing ECC, standalone `P-256`, standalone `Ed25519`/`X25519`) under `pqc-cnsa2` and emitting transition warnings under `pqc-hybrid`.

#### Scenario: CNSA 2.0 profile rejects standalone Ed25519/P-256 and passes NIST ACVP KATs + CycloneDX 1.6 CBOM
- **WHEN** `prpl check --profile pqc-cnsa2` analyzes a module calling standalone `crypto.ed25519_sign` or `P-256`, and `prpl sec --cbom` + NIST ACVP KAT tests run on a CNSA 2.0 compliant module using `ML-KEM-1024` and `ML-DSA-87`
- **THEN** standalone `Ed25519`/`P-256` fails closed with a PQC migration diagnostic, all NIST ACVP KATs pass identically across VM/C11/LLVM, and the emitted CycloneDX 1.6 CBOM contains valid `cryptoProperties` entries

#### Scenario: Hybrid Ed25519 + ML-DSA-87 package signature and hybrid TLS 1.3 fail closed on tampering
- **WHEN** `prpl lock` verifies a `prpl-release-v3` dual-signed package where either the `Ed25519` or `ML-DSA-87` signature is tampered, and a TLS 1.3 client connects under `--profile pqc-cnsa2`
- **THEN** `prpl lock` fails closed with `E033` on either signature mismatch, and TLS 1.3 negotiates a PQC/hybrid KEM group recorded in `<out>.capabilities.json`

### Requirement: Consistent package-directory CLI contracts, actionable prerequisite diagnostics, and unambiguous security fault codes
`prpl prove`, `prpl test --fuzz`, and `prpl mutate` SHALL accept package directories (`<file|dir>`) consistently with `setup.txt` and `prpl test`, `prpl test --fuzz --json` SHALL emit structured JSON (`seed`, `iterations`, `crashes`, `faults`), Landlock LSM enforcement failures across both standalone `prpl build` binaries and `prpl profile --native --otel` SHALL use a dedicated unique fault code (distinct from `F009` array-shape faults) reporting kernel Landlock ABI, syscall, `errno`, and actionable missing path/sandbox guidance without weakening fail-closed enforcement, `--backend llvm` / WASI builds SHALL emit an explicit missing-Zig prerequisite diagnostic when `zig` is absent (`SYS-PORT-07`), and every primitive or example documented in `docs/skills/prpl-cpu-native/SKILL.md`, `docs/std/graph.md`, and `docs/guides/hypergraph-architecture.md` SHALL match the implemented runtime API and complexity guarantees.

#### Scenario: Directory prove/fuzz/mutate, native profile OTel, skill/doc examples, and dedicated Landlock fault code pass verification
- **WHEN** `prpl prove .`, `prpl test --fuzz --seed 32901 --json .`, `prpl mutate core.prpl` (with sibling `core_test.prpl`), `prpl profile --native --otel stream`, and E2E doc-tests for `prpl-cpu-native/SKILL.md`, `docs/std/graph.md`, and `docs/guides/hypergraph-architecture.md` run, and `prpl diag` inspects the Landlock fault code
- **THEN** `prpl prove .` discovers and proves package files, `prpl test --fuzz --json .` emits valid structured JSON, `prpl mutate` discovers sibling tests, `prpl profile --native --otel` emits valid OTel spans or the unique cataloged Landlock fault code with ABI/syscall/`errno` details, and all skill and `std/graph` doc snippets execute cleanly without `E002` or API misuse

### Requirement: HyperVec Paper v1.0.3 formal publication and Zenodo release
`docs/research/hypergraph-vectors/PAPER.md` SHALL be upgraded from `v1.0.2` to `v1.0.3` with Sections `§5.7–§5.11` (Tiered O(1)-First Escalation, Bidirectional Typed-Hypergraph Search, Centered HyperVec & Q16.16 GBDT, ReLU-Norm Cross-Attention / Zero-PGO Cluster Layout / LSP / `prpl graph debt`, Daniel Lemire SIMD/Bitset Accelerators, and Requirements-Directed Regression Prevention + SQLite Schema v2), Theorems `16–25` (`proofs/16..25_*.smt2` verified `unsat` in Z3), Daniel Lemire citations `[36]–[43]`, refreshed `§7` empirical tables, and an offline-reproducible Zenodo `v1.0.3` publication bundle.

#### Scenario: Paper v1.0.3 bundle builds cleanly with 25/25 Z3 proofs passing
- **WHEN** `python3 -B docs/research/hypergraph-vectors/publish_zenodo.py --build --dry-run` and `z3` run on `docs/research/hypergraph-vectors/proofs/01..25*.smt2`
- **THEN** all `25/25` proofs match expected `unsat`/`sat` verdicts, `PAPER.html`/`PAPER.pdf`/`SHA256SUMS.txt`/`dist/hypervec-zenodo.zip` build cleanly, and prose passes `<= 20` words/sentence
