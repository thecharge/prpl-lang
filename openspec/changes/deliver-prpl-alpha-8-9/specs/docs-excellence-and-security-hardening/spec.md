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

### Requirement: Consistent package-directory CLI contracts and unambiguous security fault codes
`prpl prove`, `prpl test --fuzz`, and `prpl mutate` SHALL accept package directories (`<file|dir>`) consistently with `setup.txt` and `prpl test`, `prpl test --fuzz --json` SHALL emit structured JSON (`seed`, `iterations`, `crashes`, `faults`), and Landlock LSM enforcement failures SHALL use a dedicated unique fault code (distinct from `F009` array-shape faults) reporting kernel Landlock ABI, syscall, and `errno` without weakening fail-closed enforcement.

#### Scenario: Directory prove/fuzz/mutate and dedicated Landlock fault code pass verification
- **WHEN** `prpl prove .`, `prpl test --fuzz --seed 32901 --json .`, and `prpl mutate core.prpl` (with sibling `core_test.prpl`) run on a multi-file package, and `prpl diag` inspects the Landlock fault code
- **THEN** `prpl prove .` discovers and proves package files, `prpl test --fuzz --json .` emits valid structured JSON, `prpl mutate` discovers sibling tests, and Landlock uses a unique cataloged fault code distinct from `F009`

### Requirement: HyperVec Paper v1.0.3 formal publication and Zenodo release
`docs/research/hypergraph-vectors/PAPER.md` SHALL be upgraded from `v1.0.2` to `v1.0.3` with Sections `§5.7–§5.11` (Tiered O(1)-First Escalation, Bidirectional Typed-Hypergraph Search, Centered HyperVec & Q16.16 GBDT, ReLU-Norm Cross-Attention / Zero-PGO Cluster Layout / LSP / `prpl graph debt`, Daniel Lemire SIMD/Bitset Accelerators, and Requirements-Directed Regression Prevention + SQLite Schema v2), Theorems `16–25` (`proofs/16..25_*.smt2` verified `unsat` in Z3), Daniel Lemire citations `[36]–[43]`, refreshed `§7` empirical tables, and an offline-reproducible Zenodo `v1.0.3` publication bundle.

#### Scenario: Paper v1.0.3 bundle builds cleanly with 25/25 Z3 proofs passing
- **WHEN** `python3 -B docs/research/hypergraph-vectors/publish_zenodo.py --build --dry-run` and `z3` run on `docs/research/hypergraph-vectors/proofs/01..25*.smt2`
- **THEN** all `25/25` proofs match expected `unsat`/`sat` verdicts, `PAPER.html`/`PAPER.pdf`/`SHA256SUMS.txt`/`dist/hypervec-zenodo.zip` build cleanly, and prose passes `<= 20` words/sentence
