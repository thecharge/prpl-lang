# PRPL Security Threat Model and Assurance Matrix

This document maps PRPL `v1.0.0-alpha.8.9` security threats to mitigations, policy controls, and executable tests.
It covers the compiler, package manager, VM, native C11 runtime, HDL backend, MCP server, and LSP/DAP tooling.
Every STRIDE category links to automated regressions in `tests/security/run_stride_suite.py` and crate test suites.

## Scope and Trust Boundaries

PRPL treats source files, package manifests, registry bundles, network frames, and environment inputs as untrusted.
Trust boundaries isolate the compiler, VM sandbox, native Landlock/seccomp process, MCP workspace jail, and release pipeline.
All security controls fail closed when validation, signature verification, or proof checking returns an error or unknown state.

## STRIDE Threat and Assurance Matrix

### 1. Spoofing (S)

| Threat ID | Component | Vulnerability Class | Mitigation | Policy ID | Executable Test ID |
| --- | --- | --- | --- | --- | --- |
| `S-01` | `prpl-pkg` (`fetch/signature.rs`) | PQC or HMAC trust-root algorithm-switch downgrade. | Pin allowed algorithms to configured trust roots and reject unpinned switches. | `E033` / `SEC-S-01` | `test_s8_pqc_trust_root_and_jwt_claim_spoofing_blocked` (`pqc_signature.rs`) |
| `S-02` | `prpl-backend-c11` (`std_crypto_ext.c`) | JWT header `"alg":"none"` or `"RS256"` algorithm confusion. | Parse JWT header JSON strictly and enforce exact expected `"alg"` match. | `SEC-S-02` | `std_crypto_ext` JWT negative checks |
| `S-03` | `prpl-stdlib` (`jwt_paseto.rs`) | JWT string-value or nested-object claim spoofing for `"exp"` and `"alg"`. | Decode top-level JSON objects instead of scanning raw substrings. | `SEC-S-03` | `test_s8_pqc_trust_root_and_jwt_claim_spoofing_blocked` (`jwt_claim_spoofing.rs`) |
| `S-04` | `prpl-pkg` (`fetch/protocol.rs`) | Unauthenticated Rekor Merkle inclusion bundle forgery. | Enforce trusted log verification and valid Merkle inclusion proof for bundles. | `E033` / `SEC-S-04` | `registry_protocols.rs` (`public_registry_protocol`) |
| `S-05` | `prpl-pkg` / CLI / IDE / Stage RPC | Lockfile tamper, git option injection, compiler hijack, and unauthenticated RPC frames. | Verify lockfile hashes, reject option URLs, pin compilers, and enforce HMAC-SHA256. | `E033` / `E050` | `test_s1` through `test_s7` |

### 2. Tampering (T)

| Threat ID | Component | Vulnerability Class | Mitigation | Policy ID | Executable Test ID |
| --- | --- | --- | --- | --- | --- |
| `T-01` | `prpl-backend-hdl` (`lower_stmt.rs`, `lower_expr.rs`) | Vacuous `1'b1` SVA hardware proofs and dropped nested `if` or loop bodies. | Lower full nested control flow and emit real SVA proof predicates. | `SEC-T-01` | `test_t6_licm_impure_bounds_and_hdl_proofs_sound` (`hdl_backend.rs`) |
| `T-02` | `prpl-backend-hdl` (`emit_sv.rs`) | Unsafe clock-domain crossing metastability and silent bit-width truncation. | Enforce synchronizer checks and explicit width-safe SystemVerilog emission. | `SEC-T-02` | `test_t6_licm_impure_bounds_and_hdl_proofs_sound` (`hdl_backend.rs`) |
| `T-03` | `prpl-opt` (`passes.rs`) | LICM impure range-bound double evaluation and CSE string key collisions. | Gate hoisting on purity and use collision-free CSE expression keys. | `SEC-T-03` | `test_t6_licm_impure_bounds_and_hdl_proofs_sound` (`licm_and_cse_soundness.rs`) |
| `T-04` | `scripts/build_pages.py` | Silent stripping of benchmark receipts during site generation. | Fail build checks when required benchmark receipts are missing or stripped. | `SEC-T-04` | `scripts/build_pages.py --check-drift` |
| `T-05` | Runtime / C11 / Packaging / OpenAPI | Checkpoint tamper, C11 string escape injection, copyleft license, and route auth drift. | Verify checkpoint SHA-256, escape C11 literals, enforce allowlists, and scope auth. | `E052` / `SEC-T-05` | `test_t1` through `test_t5` |

### 3. Repudiation (R)

| Threat ID | Component | Vulnerability Class | Mitigation | Policy ID | Executable Test ID |
| --- | --- | --- | --- | --- | --- |
| `R-01` | Release pipeline (`packaging/`, `scripts/`) | Unauthenticated release evidence without verifiable provenance. | Sign release manifests and bind digests to reproducible build outputs. | `SEC-R-01` | `test_s5_release_compiler_selection`, `test_t4_packaged_compiler_identity` |
| `R-02` | `prpl-cli` (`commands_audit/cbom.rs`) | Missing CycloneDX 1.6 Cryptography Bill of Materials (CBOM). | Emit hypergraph-backed CycloneDX 1.6 CBOM via `prpl sec --cbom`. | `SEC-R-02` | `test_r3_mcp_prove_fails_closed_and_cbom_emitted` |
| `R-03` | Release signing (`prpl-pkg`) | Non-dual-signed release manifests lacking PQC co-signatures. | Support and verify dual `Ed25519 + ML-DSA-87` release signatures (`prpl-release-v3`). | `E033` / `SEC-R-03` | `test_s8_pqc_trust_root_and_jwt_claim_spoofing_blocked` (`pqc_signature.rs`) |
| `R-04` | `prpl-mcp` (`tools.rs`) | Fail-open `prpl_prove` reporting success on `Unknown` or `Timeout` solver outcomes. | Mark `ok: true` only when every obligation has status `Proved`. | `SEC-R-04` | `test_r3_mcp_prove_fails_closed_and_cbom_emitted` (`security_regressions.rs`) |
| `R-05` | `prpl-check` (`compliance/security.rs`) | Suppressed hardcoded secrets or weak cryptography diagnostics. | Forbid escape hatches for `E035` secrets and `E036` weak crypto. | `E035` / `E036` | `test_r1_hardcoded_secret_e035_cannot_be_bypassed`, `test_r2_weak_crypto_e036_cannot_be_bypassed` |

### 4. Information Disclosure (I)

| Threat ID | Component | Vulnerability Class | Mitigation | Policy ID | Executable Test ID |
| --- | --- | --- | --- | --- | --- |
| `I-01` | `prpl-backend-c11` (`std_crypto*.c`) | Missing zeroization of secret keys, PRK, OTK, shared secrets, DK, and CSPRNG buffers. | Wipe every secret stack and heap buffer with volatile zeroization before release. | `SEC-I-01` | `scripts/verify_runtime_c11.sh`, `test_i4_stage_disconnect_zeroizes_scratch` |
| `I-02` | `prpl-backend-c11` (`std_os.c`) | Subprocess inherited file descriptor leak for descriptors `>= 3`. | Close all inherited descriptors `>= 3` in the child before `exec`. | `SEC-I-02` | `scripts/verify_runtime_c11.sh` |
| `I-03` | `prpl-mcp` (`resources.rs`) | Symlinked `pkg.toml` workspace jail escape on `resources/read`. | Canonicalize target paths and reject symlinks resolving outside workspace root. | `SEC-I-03` | `test_i5_mcp_manifest_symlink_jail_enforced` (`security_regressions.rs`) |
| `I-04` | `prpl-backend-c11` (`http_tls.c`) | CNSA 2.0 profile silent downgrade to classical P-384 key exchange. | Fail closed when CNSA 2.0 PQC groups (`MLKEM1024`) cannot be configured. | `SEC-I-04` | `scripts/verify_runtime_c11.sh` |
| `I-05` | `prpl-check` / `prpl-doc` / `prpl-pkg` / Stage RPC | Taint laundering, doc path traversal, HTTP token leak, and retained RPC buffers. | Enforce `E016` taint flow, `E039` path containment, HTTPS checks, and buffer wipe. | `E016` / `E039` | `test_i1` through `test_i4` |

### 5. Denial of Service (D)

| Threat ID | Component | Vulnerability Class | Mitigation | Policy ID | Executable Test ID |
| --- | --- | --- | --- | --- | --- |
| `D-01` | `prpl-lsp` (`dap.rs`) | Unbounded `Content-Length` frame allocation causing OOM crash in DAP. | Enforce a strict maximum DAP frame byte limit before allocating buffers. | `SEC-D-01` | `dap_e2e.rs` |
| `D-02` | `prpl-query` (`snapshot/codec.rs`) | Unbounded `Vec::with_capacity` OOM from crafted `.prplg` section counts. | Validate section counts against payload bounds before pre-allocation. | `SEC-D-02` | `test_d6_snapshot_codec_and_vm_read_oom_bounded` (`snapshot_codec_dos.rs`) |
| `D-03` | `prpl-vm` (`fs_regex/ops.rs`, `os_calls.rs`) | Unbounded `fs.seek_read` and `os.stdin_read_bytes` allocation causing OOM. | Cap read sizes against strict runtime limits before allocation. | `SEC-D-03` | `test_d6_snapshot_codec_and_vm_read_oom_bounded` (`sandbox_and_dos_security.rs`) |
| `D-04` | `prpl-backend-c11` (`std_os.c`) | Subprocess `timeout_ms` `waitpid` hang without `SIGKILL` termination. | Poll with deadline and send `SIGKILL` plus reap when timeout expires. | `SEC-D-04` | `scripts/verify_runtime_c11.sh` |
| `D-05` | `prpl-backend-c11` (`std_crypto_ext.c`) | PBKDF2 64-bit to 32-bit `iters` truncation allowing zero or wrapped counts. | Validate 64-bit iteration bounds before narrowing and reject out-of-range inputs. | `SEC-D-05` | `scripts/verify_runtime_c11.sh` |
| `D-06` | Parser / VM / C11 / Stage RPC | Deep nesting crashes, unbounded memory growth, and Slowloris socket stalls. | Enforce recursion caps, `mem.limit` `F005` traps, and socket timeouts. | `F005` / `SEC-D-06` | `test_d1` through `test_d5` |

### 6. Elevation of Privilege (E)

| Threat ID | Component | Vulnerability Class | Mitigation | Policy ID | Executable Test ID |
| --- | --- | --- | --- | --- | --- |
| `E-01` | `prpl-vm` (`fs_regex/`, `os_calls.rs`) | VM `std/fs` and `std/os` sandbox escape ignoring `sandbox_fs`. | Gate every host filesystem, process, and environment builtin on `sandbox_fs`. | `SEC-E-01` | `test_e5_vm_sandbox_fs_and_temp_file_traversal_blocked` (`sandbox_and_dos_security.rs`) |
| `E-02` | `prpl-vm` (`fs_regex/ops.rs`) | `fs.temp_file(prefix)` path traversal outside the temporary directory. | Reject path separators, parent segments (`..`), and absolute paths in prefixes. | `SEC-E-02` | `test_e5_vm_sandbox_fs_and_temp_file_traversal_blocked` (`sandbox_and_dos_security.rs`) |
| `E-03` | `prpl-check` (`compliance/security.rs`) | Bypassed `E016` taint sinks for `os.run`, variable shells, pipes, and `fs.*` paths. | Track taint across command args, shell variables, pipes, interpreters, and `fs.*` paths. | `E016` / `SEC-E-03` | `test_e4_taint_sinks_os_run_and_fs_paths_blocked_e016` (`adversarial_taint_security.rs`) |
| `E-04` | `prpl-pkg` / Packaging / Supply Chain | Capability escalation, privileged containers, and unverified crate advisories. | Enforce `E015` attenuation, rootless user `10001`, and `cargo deny` checks. | `E015` / `SEC-E-04` | `test_e1` through `test_e3` |

## Verification Commands

Run the full STRIDE regression suite and policy validators before every release.

```sh
cargo build --locked -p prpl-cli
PRPL_BIN="$PWD/target/debug/prpl" python3 -B tests/security/run_stride_suite.py
python3 -B scripts/check_prose.py security/THREAT_MODEL.md
tooling/standards/run.sh tooling/standards/hygiene.py
```
