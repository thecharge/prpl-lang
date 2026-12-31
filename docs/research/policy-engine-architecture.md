# Hypergraph Policy Engine Architecture and Formal Verification

**Author:** PRPL Language Project

**Date:** December 31, 2026

**Version:** 1.0.0-alpha.8.9

**Status:** Research Specification & Formal Verification Study

**Keywords:** policy engine, hypergraph, fail-closed verification, AWS Cedar, OPA Rego, Souffle Datalog, in-toto, SLSA, SMT-LIB2, Z3, Quint, Apalache, monotonic ratchet, STRIDE

### Abstract

Modern compilers and multi-language codebases need strict security, quality, and performance gates. Hardcoding policy rules inside compiler binaries slows experimentation and blocks cross-language adoption. This document specifies the **Hypergraph Policy Engine** for `prpl-lang`.

The engine decouples policy packs from compiler source code using external TOML manifests. Operators load packs through `--policy-dir`, `PRPL_POLICY_DIR`, or `pkg.toml` `[policy]` settings. Every policy evaluates deterministically against hypergraph queries, metric ratchets, static invariants, or plugins.

A formal join-semilattice guarantees **fail-closed halt soundness** and **locked-policy non-weakening**. Six **SMT-LIB2** obligations prove these invariants in Z3 `4.13.4` (`6/6 unsat`). A **Quint** state machine verifies the full lifecycle under Apalache bounded model checking.

> [!IMPORTANT]
> **Core Security Law:** Untrusted overlays may strengthen checks or tune unlocked rules. Overlays never weaken locked root policies, disable STRIDE controls, or hide regressions.

---

## 1. Real-World and Academic Foundations

This architecture synthesizes five proven policy and program-analysis systems. Each foundation addresses a distinct failure mode in multi-language verification pipelines.

### 1.1 AWS Cedar (Cutler et al., OOPSLA 2024)

AWS Cedar separates authorization policy from application logic using a decidable language [1]. Cedar enforces **forbid-overrides-permit** semantics so a single explicit forbid always dominates permits. The authors formalized Cedar in Lean and built a sound SMT encoding for automated policy analysis [1].

PRPL adopts Cedar's core lattice law as **halt-overrides-allow**. Any active enforced stoppable policy returning `Fail` or `Error` forces a global `Halt`. Like Cedar, PRPL encodes its decision semantics directly in Z3 to rule out composition bugs.

### 1.2 Open Policy Agent (OPA) and Rego

OPA decouples policy-as-code from host services using external policy bundles and decision logs. Teams author, version, and roll out rules without recompiling host binaries.

PRPL adopts OPA's external bundle workflow through off-codebase TOML policy packs and JSON decision receipts. Unlike Rego, PRPL avoids Turing-complete policy loops inside the decision combinator. Bounded evaluators guarantee deterministic termination and predictable CI latency.

### 1.3 Souffle Datalog, CodeQL, and Semgrep

Souffle compiles stratified Datalog rules into specialized C++ analyzers for whole-program static analysis [2]. CodeQL and Semgrep extend declarative graph queries across multiple programming languages.

PRPL adopts declarative relational queries through its `graph_query` evaluator. Policies query the offline SQLite hypergraph using materialized CTEs and packed CSR projections. This approach supports PRPL, Rust, C11, SystemVerilog, Python, and wildcard targets uniformly.

### 1.4 in-toto and SLSA Supply-Chain Attestations

The in-toto framework binds signed supply-chain layouts to cryptographic link metadata across build steps [3]. SLSA builds on these attestations to verify artifact provenance and build integrity.

PRPL adopts signed policy pack manifests, SHA-256 baseline digests, and tamper-evident release receipts. Every policy decision binds the pack digest, evaluator verdict, and git commit hash. Any digest mismatch invalidates cached evidence fail-closed.

### 1.5 Bazel / Buck2 Aspects and SonarQube Quality Profiles

Bazel and Buck2 aspects attach cross-language analysis rules to build graphs without altering source targets. SonarQube Quality Profiles organize language rules into inheritable organization and project profiles.

PRPL combines both ideas into layered **Policy Packs** and **Overlay Inheritance**. Organizations lock baseline security profiles at the root layer. Repositories add language-specific rules or local experiment overlays without weakening locked controls.

### 1.6 Comparative Design Matrix

| System | Policy Form | Composition Law | Decidability / Formal Proof | Off-Codebase Packs | PRPL Adoption |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **AWS Cedar** [1] | Typed DSL | Forbid overrides permit | Lean + SMT-LIB2 | Yes (JSON/Cedar) | Halt-overrides lattice and Z3 proofs |
| **OPA / Rego** | Datalog-like DSL | User-defined rules | General (non-terminating risk) | Yes (OCI bundles) | External packs and decision logs |
| **Souffle** [2] | Stratified Datalog | Least fixed point | Polynomial per stratum | Yes (`.dl` files) | `graph_query` over SQLite hypergraph |
| **in-toto / SLSA** [3] | Signed layouts | All steps verified | Cryptographic link chain | Yes (signed JSON) | Pack SHA-256 digests and receipts |
| **Bazel / Sonar** | Aspects / profiles | Profile inheritance | Rule-dependent | Yes (profiles) | Multi-language packs and overlays |
| **PRPL Engine** | External TOML | Halt-overrides + Lock | Z3 (`6/6`) + Quint/Apalache | Yes (`--policy-dir`) | Unified fail-closed multi-language engine |

---

## 2. Off-Codebase Policy Pack Architecture

Policies live outside the compiler binary so teams can evolve rules without recompiling `prpl`.

### 2.1 Discovery and Overlay Precedence

The engine resolves policy packs in a fixed four-tier order:

1. **Root/Org Pack:** Built-in root defaults or `--root-policy-dir` (`PRPL_ROOT_POLICY_DIR`).
2. **External Policy Directory:** Shared packs loaded from `--policy-dir <path>` or `PRPL_POLICY_DIR`.
3. **Project Pack:** Repository packs declared in `pkg.toml` under `[policy]`.
4. **Experiment/Local Overlay:** Temporary overrides passed via `--policy-overlay <path>` or `PRPL_POLICY_OVERLAY`.

Later tiers override earlier tiers only for unlocked policies. Locked policies from any earlier tier resist downgrade across all downstream tiers.

### 2.2 Project Configuration (`pkg.toml`)

Repositories opt into external packs and overlays inside `pkg.toml`:

```toml
[policy]
dir = "../org-policies"
overlays = ["policies/repo-overrides.toml"]
strict_ratchet = true
baseline_file = "policies/baselines.json"
```

### 2.3 Policy Pack TOML Schema (`schema_version = 1`)

Each `*.toml` file in a policy directory defines one `[pack]` header and one or more `[[policy]]` entries.

#### Pack Header Fields (`[pack]`)

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `pack_id` | `string` | Yes | Unique pack identifier (for example, `prpl.security.stride`). |
| `version` | `string` | Yes | Semantic version of the policy pack. |
| `schema_version` | `integer` | Yes | Schema version; must equal `1`. |
| `languages` | `array<string>` | Yes | Target languages (`prpl`, `rust`, `c11`, `sv`, `python`, `*`). |
| `description` | `string` | No | Human-readable summary of pack scope. |
| `sha256` | `string` | No | Optional digest for supply-chain attestation pinning. |

#### Policy Rule Fields (`[[policy]]`)

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `id` | `string` | Yes | Globally unique policy rule identifier. |
| `domain` | `string` | Yes | Domain (`security`, `performance`, `quality`, `supply_chain`, `formal`). |
| `threat_ids` | `array<string>` | No | Mapped STRIDE threat IDs (`S-*`, `T-*`, `R-*`, `I-*`, `D-*`, `E-*`). |
| `languages` | `array<string>` | Yes | Languages matched by this rule (`*` matches all). |
| `evaluator` | `string` | Yes | `graph_query`, `metric_ratchet`, `static_invariant`, or `external_plugin`. |
| `mode` | `string` | Yes | `enforce`, `warn`, `audit`, or `off`. |
| `stoppable` | `bool` | Yes | When `true` and `mode = "enforce"`, failure halts execution. |
| `locked` | `bool` | Yes | When `true`, downstream overlays cannot weaken or remove this rule. |
| `baseline_ref` | `string` | No | Baseline key in `baselines.json` for `metric_ratchet` rules. |
| `params` | `table` | No | Evaluator-specific parameters (SQL query ID, tolerance, direction, binary). |

### 2.4 Concrete Policy Pack Examples

#### Root Security and Ratchet Pack (`org-policies/root-security.toml`)

```toml
[pack]
pack_id = "org.prpl.root"
version = "1.0.0"
schema_version = 1
languages = ["prpl", "rust", "c11", "sv", "python", "*"]
description = "Locked organization security and monotonic release gates."

[[policy]]
id = "sec.stride.unsafe_c_sink"
domain = "security"
threat_ids = ["T-01", "E-02"]
languages = ["c11", "rust"]
evaluator = "graph_query"
mode = "enforce"
stoppable = true
locked = true
params = { query = "unchecked_c11_sink_reachability", max_findings = 0 }

[[policy]]
id = "perf.ratchet.mutation_kill"
domain = "quality"
threat_ids = []
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
baseline_ref = "mutation_kill_bps"
params = { direction = "higher_is_better", tolerance_bps = 0 }

[[policy]]
id = "perf.ratchet.peak_rss_mib"
domain = "performance"
threat_ids = ["D-01"]
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
baseline_ref = "peak_rss_mib"
params = { direction = "lower_is_better", tolerance_bps = 0 }
```

#### Local Experiment Overlay (`policies/experiment.toml`)

```toml
[pack]
pack_id = "local.experiment"
version = "0.1.0"
schema_version = 1
languages = ["prpl", "python"]
description = "Experimental complexity check; cannot weaken locked root rules."

[[policy]]
id = "style.experimental.doc_density"
domain = "quality"
threat_ids = []
languages = ["prpl", "python"]
evaluator = "static_invariant"
mode = "warn"
stoppable = false
locked = false
params = { min_doc_ratio_bps = 1500 }
```

---

## 3. Overlay and Composition Lattice Semantics

The engine defines three finite totally ordered lattices:

- **Mode Lattice:** `Off(0) < Audit(1) < Warn(2) < Enforce(3)`.
- **Verdict Domain:** `Pass(0)`, `Warn(1)`, `Fail(2)`, `Error(3)`.
- **Decision Lattice:** `Allow(0) < Warn(1) < Halt(2)`.

### 3.1 Single-Policy Effect

Each active policy maps `(mode, stoppable, verdict)` to a local decision:

- `Enforce` with `stoppable = true` and verdict `Fail` or `Error` yields `Halt`.
- `Enforce` with `stoppable = false` and verdict `Fail` or `Error` yields `Warn`.
- `Warn` with verdict `Warn`, `Fail`, or `Error` yields `Warn`.
- All other combinations yield `Allow`.

Evaluator crashes, timeouts, or missing baselines return `Error`. Under `Enforce` and `stoppable = true`, `Error` always halts fail-closed.

### 3.2 Composition and Overlay Merge Laws

Global decision composition uses the lattice join `max(d1, d2)`. This operator is commutative, associative, idempotent, monotonic, and absorbed by `Halt`.

When an overlay targets an existing policy `p`:

- If `root.locked` is `true`, `eff.mode = max(root.mode, overlay.mode)`.
- If `root.locked` is `true`, `eff.stoppable = root.stoppable || overlay.stoppable`.
- Lock bit is sticky: `eff.locked = root.locked || overlay.locked`.
- Locked policies cannot be deleted or disabled by any downstream overlay.
- If `root.locked` is `false`, the overlay replaces `mode`, `stoppable`, and `params`.

### 3.3 Monotonic Release Ratchet Arithmetic

Metric ratchets use exact integer basis points (`tol_bps` in `[0, 10000]`) to avoid floating-point drift:

- **Higher-is-better** (RPS, mutation kill score): passes iff `cur * 10000 >= base * (10000 - tol_bps)`.
- **Lower-is-better** (RSS, p99 latency, compile time, STRIDE failures): passes iff `cur * 10000 <= base * (10000 + tol_bps)`.

On a successful release with `strict_ratchet = true` (`tol_bps = 0`), baselines update monotonically: `base_hi' = max(base_hi, cur_hi)` and `base_lo' = min(base_lo, cur_lo)`.

---

## 4. Formal Verification Results

### 4.1 Z3 SMT-LIB2 Proofs (`formal/smt/policy_engine_proofs.smt2`)

All six safety obligations pass under Z3 `4.13.4` with `6/6 unsat` verdicts:

| # | Obligation | Property Proved | Z3 Verdict |
| :-: | :--- | :--- | :---: |
| **1** | **Fail-Closed Halt Soundness** | Enforced stoppable `Fail` or `Error` forces global `Halt`. | `unsat` |
| **2** | **Locked-Policy Non-Weakening** | Overlays cannot downgrade mode, clear stoppable, or strip lock. | `unsat` |
| **3** | **Composition Monotonicity** | `compose_decision` satisfies halt-overrides, commutativity, associativity, idempotence, monotonicity. | `unsat` |
| **4** | **Monotonic Release Ratchet** | Any higher-is-better or lower-is-better bound violation returns `Fail`. | `unsat` |
| **5** | **Ratchet Transitivity** | Zero-regression ratchets are transitive and prevent multi-release drift. | `unsat` |
| **6** | **STRIDE Threat Closure** | Failing locked STRIDE control never produces `Allow` under any overlay. | `unsat` |

### 4.2 Quint State-Machine Model (`formal/quint/policy_engine.qnt`)

The Quint specification models root pack loading, overlay application, unlocked policy toggling, evaluation, and release ratcheting. Four state invariants hold across all reachable traces:

- `inv_locked_never_weakened`: locked root policies remain active, locked, and unweakened.
- `inv_fail_closed_halt`: any enforced stoppable failure or error forces `D_HALT` and blocks release.
- `inv_monotonic_baseline`: `baseline_hi >= init_baseline_hi` and `baseline_lo <= init_baseline_lo`.
- `inv_stride_closure`: any failing or erroring STRIDE control forces `D_HALT` and blocks release.

Verification runs `quint typecheck`, `quint test`, `quint run` (`1,000` traces), and `quint verify` via Apalache (`--max-steps=8`) with zero violations.

---

## 5. Implementation Handoff Contract

The Implementation Agent should follow these exact interfaces:

1. **Pack Loader:** Parse TOML packs matching `schema_version = 1` from `--root-policy-dir`, `--policy-dir` (`PRPL_POLICY_DIR`), `pkg.toml` `[policy]`, and `--policy-overlay`.
2. **Overlay Merger:** Implement `merge_mode`, `merge_stoppable`, and sticky `locked` exactly as proved in `formal/smt/policy_engine_proofs.smt2`.
3. **Evaluators:** Dispatch `graph_query`, `metric_ratchet`, `static_invariant`, and `external_plugin`; map timeouts or errors to `Verdict::Error`.
4. **Decision Combinator:** Fold local effects with `max` (`Allow < Warn < Halt`); exit non-zero on `Halt`.
5. **Decision Receipt:** Emit deterministic JSON containing pack SHA-256 digests, per-policy verdicts, effective modes, and final decision.

---

## 6. References

[1] J. W. Cutler, C. Disselkoen, A. Eline, S. He, K. Headley, M. Hicks, K. Hietala, E. Ioannidis, J. Kastner, A. Mamat, and D. McAdams. "Cedar: A New Language for Expressive, Fast, Safe, and Analyzable Authorization." Proceedings of the ACM on Programming Languages (OOPSLA 2024). DOI: 10.1145/3649835.

[2] H. Jordan, B. Scholz, and P. Subotic. "Souffle: On Synthesis of Program Analyzers." Computer Aided Verification (CAV 2016), LNCS 9780, pp. 422-430. DOI: 10.1007/978-3-319-41540-6_23.

[3] S. Torres-Arias, H. Afzali, T. K. Kuppusamy, R. Curtmola, and J. Cappos. "in-toto: Providing farm-to-table guarantees for bits and bytes." 28th USENIX Security Symposium (USENIX Security 2019).
