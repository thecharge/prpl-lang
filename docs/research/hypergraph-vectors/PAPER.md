# HyperVec: Hybrid Exact Hypergraphs and Quantized Structural Vectors for Language-Agnostic Code Analysis and Fail-Closed Verification

**Author:** Radoslav Sandov (PRPL Language Project)

**Date:** December 31, 2026

**Version:** 1.0.3

**Status:** Research Technical Report & Formal Verification Study

**GitHub Repository:** https://github.com/thecharge/prpl-lang

**Paper & Proofs:** https://github.com/thecharge/prpl-lang/tree/main/docs/research/hypergraph-vectors

**Keywords:** language-agnostic static analysis, hypergraph, HGNN diffusion, directed greybox fuzzing, hypergraph edit distance, causal edge-cut sensitivity, SQ8 quantization, O(1) memory, fail-closed verification, SMT-LIB2, Z3, SQLite

### Abstract

Modern codebases mix many languages, runtime profiles, and native libraries. Exact graph queries catch hard bugs but miss near-duplicate patterns and cold branches. Vector search finds similar code fast but cannot prove safety. This paper presents **HyperVec**, a hybrid architecture implemented and verified in `prpl-lang`.

HyperVec pairs a **hypergraph** (one edge linking many nodes) with **SQ8 quantization** (packing decimals into 8-bit integers). It adds five pillars plus **Proof-Carrying Incremental Computation**: packed CSR projections, typed evidence lattices, vector interning, and certified optimization. Version `1.0.3` adds bidirectional search, centered SQ8 geometry, Q16.16 GBDT ranking, Lemire SIMD kernels, and regression gates. All indexing runs offline in SQLite with zero cloud calls. We evaluate `3,246` files (`16,783` functions, `107,278` nodes) and check `25` **SMT-LIB2** proofs in Z3 4.13.4 (`0.27 s`). Incremental updates take `350 ms`, and **fail-closed** rules ensure vectors never hide safety failures.

> [!IMPORTANT]
> **Core Architectural Law:** Vectors, diffusion, and fuzzers rank and triage candidates. Exact hypergraph queries, SHA-256 hashes, type checks, CBMC, and Z3 prove, cache, and block.

---

## 1. Executive Verdict Table

HyperVec combines a 3-table **UUIDv7** (time-ordered unique ID) SQLite hypergraph with offline 8-bit structural vectors. Any multi-language codebase or compiler can adopt this design. We test six core hypotheses and five extended pillars on `prpl-lang`. Z3 4.13.4 checks every bound.

### 1.1 Foundational Hypotheses (H1–H6)

| # | Hypothesis | Verdict | What Is Proved True | Exact Bound or Falsification |
| :-: | :--- | :--- | :--- | :--- |
| **H1** | **Cross-Language Clones** (Type-1, Type-2, Type-3) | **Proved True** | Type-1 (`fn_body` SHA-256) and Type-2 token hashes are exact. 64-dim SQ8 vectors retrieve Type-3 clones in `< 0.15 ms`. | **Cosine similarity** (angle score in `[-1, 1]`) ranks candidates only. Exact token or AST diffs confirm clones (`0.0171` max error). |
| **H2** | **Build & Optimization Grouping** (CGU/LTO, cache) | **Partially True** | Structural vectors group shared helpers and SIMD kernels. Exact `idx:fn_call` edges guide codegen layout. | **Falsified for cache reuse.** Cache hits need exact SHA-256 `CacheMatrixKey` digests. Proof 02 keeps `idx:dep` exact. |
| **H3** | **Security & Supply Chain** (STRIDE, crates, C11) | **Partially True** | Indexing `247` external crates and `103` C11 sink files (`430` edges) gives exact reachability. Vectors rank risky C11 sites. | Vector proximity never proves security. Exact STRIDE controls (`26`), type checks, and CBMC/Z3 stay mandatory (Proof 03). |
| **H4** | **Code Style & Quality Drift** (boilerplate, limits) | **Proved True (Triage)** | 64-dim vectors spot copy-pasted builders and constant drift across crates. Everything runs offline without external LLMs. | Hard limits (`LOC <= 1000`, `FN <= 80`, `CC <= 15`, `nesting <= 4`) stay exact SQL gates. |
| **H5** | **Mutation Intelligence** (prioritize, deduplicate) | **Proved True (Replay)** | Live DB holds `42,227` `idx:mut_site` edges and `27,747` unique `mut_id` hashes (`14,480` duplicates). Vectors rank `11,333` runs. | Vectors never auto-waive **equivalent mutants** (changes with identical behavior). Waiver requires exact compiler or SMT proof (`E044`). |
| **H6** | **Defect Prediction** (leaks, segfaults) | **Falsified as Proof** | Vector triage directs formal proof time to risky C11 and loop sites. Composition with exact queries is fail-closed (Proof 03). | **Falsified as safety verifier.** Proof 04 shows two functions with $\cos(u, v) = 0.9980$ and opposite safety verdicts. |

### 1.2 Extended Verification & Performance Pillars (P1–P5)

| # | Extended Pillar | Verdict | Core Mechanism | Formal Proof / Measured Guarantee |
| :-: | :--- | :--- | :--- | :--- |
| **P1** | **Static Fusion & Laplacian Diffusion** | **Proved (Model)** | Keeps cold branches as `obs:unobserved` edges and diffuses risk via unit-weight incidence normalization with `[0, 1]` clamp. | Proof 05 (`unsat`): proves `[0, 1]` bounds and contraction under non-expansive convex aggregation ($\alpha \in (0, 1)$). |
| **P2** | **Closed-Loop Guided Fuzzer** | **Proved (Model)** | Ranks unobserved high-risk edges, generates fuzz targets, and ingests `run:fuzz_trace` back into edge weights. | Proof 06 (`unsat`): strictly reduces unobserved high-risk mass; crashes strictly dominate heuristics (`[2.5, 3.5]`). |
| **P3** | **Temporal Graph & Vector Drift** | **Proved (Model)** | Tracks commit snapshots $H_{t-1} \to H_t$ with a labeled-edge symmetric-difference metric and per-function SQ8 drift $\Delta_v(t)$. | Proof 07 (`unsat`): proves all four metric axioms and exact bounded drift $\Delta_v \in [0, 2]$. |
| **P4** | **Structural Graph-Intervention Impact** | **Proved (Model)** | Removes a target edge or node via `impact` and computes structural reachability blast-radius ratio $\mathcal{S}(e)$. | Proof 08 (`unsat`): proves $\mathcal{S}(e) \in [0, 1]$, subgraph monotonicity, and strict positivity iff $e$ is critical. |
| **P5** | **$O(1)$ Memory & Performance** | **Verified Live** | Unifies $O(\Delta)$ indexing, $O(1)$ loop scratch-arena rewind (`mem.limit`), zero-copy search, and flat-memory maps. | `350 ms` incremental (`3,191` files, `v1.0.0` baseline); `1.475 ms` 8k search; `5.425 ms` 100k `map.set`; `3.1x` 1T feed ranker (`654` vs `210 feeds/s`). |

---

## 2. Literature Review & Theoretical Grounding

HyperVec builds on ten peer-reviewed research areas. Each area defines one strict boundary in our architecture.

1. **Graph & AST Kernels (H1, H4):** Shervashidze et al. [1] introduce Weisfeiler-Lehman subtree kernels that compare graphs in linear time. Deterministic structural hashing therefore scales without neural training.
2. **Code Clone Taxonomy (H1):** Baxter et al. [2] hash AST subtrees to detect clones. Roy and Cordy [3] define Type-1, Type-2, Type-3, and Type-4 clones. Jiang et al. [4] (DECKARD) project subtrees into numeric vectors for fast clustering.
3. **Fast Vector Search (H1, H4, H5):** Malkov and Yashunin [5] introduce **HNSW** (a multi-layer neighbor graph) for $O(\log N)$ lookup. Jégou et al. [6] formalize compact vector quantization. HyperVec uses symmetric SQ8 quantization with an exact Z3 bound.
4. **Mutation Testing (H5):** Jia and Harman [7] survey mutation testing and the undecidable Equivalent Mutant Problem. Papadakis et al. [8] separate fast heuristic ranking from exact equivalence proofs.
5. **SMT & Translation Validation (H2, H3, H6):** de Moura and Bjørner [9] build the Z3 SMT solver. Lopes et al. [10] (Alive2) validate LLVM passes with bounded SMT proofs.
6. **Supply-Chain Security (H3):** Ohm et al. [11] show real attacks hide in transitive crates and native hooks. HyperVec indexes `247` external crates and `103` C11 sink files.
7. **Hypergraph Diffusion (P1):** Zhou et al. [13] define the general weighted hypergraph Laplacian with arbitrary edge weights $\mathbf{W}$. Feng et al. [12] build **HGNN** layers with $\mathbf{D}_v^{-1/2}\mathbf{H}\mathbf{W}\mathbf{D}_e^{-1}\mathbf{H}^\top\mathbf{D}_v^{-1/2}$. PRPL runs unit-weight incidence normalization ($\mathbf{W} = \mathbf{I}$) with an element-wise `[0, 1]` clamp and no learned weights.
8. **Directed Greybox Fuzzing (P2):** Böhme et al. [14] (AFLGo) steer fuzzing energy toward high-risk target sites using call-graph distances. HyperVec closes this loop by writing `run:fuzz_trace` back into SQLite.
9. **Graph Edit Distance & Program Slicing (P3, P4):** Bunke [15] relates graph edit distance to maximum common subgraphs. Horwitz et al. [16] introduce **System Dependence Graphs** (interprocedural slicing) to compute exact downstream reachability.
10. **Structural Graph Intervention (P4):** Pearl [17] formalizes structural graph surgery via the $\operatorname{do}(\cdot)$ operator. HyperVec borrows this structural-cut analogy to compute deterministic reachability impact, not statistical causal inference.
11. **Code Property Graphs & Compiled Datalog Analysis (SAST/CxAST):** Yamaguchi et al. [28] unify AST, control-flow, and data-flow graphs into Code Property Graphs (CPGs) for vulnerability discovery. Scholz et al. [29] and Jordan et al. [30] (Soufflé) compile Datalog program analyses to cache-friendly native structures. HyperVec projects its 3-table SQLite hypergraph into a revision-locked dual-orientation Packed CSR for single-pass multi-domain reachability.
12. **Semantic Code Embeddings, Mutant Schemata & Region Memory:** Alon et al. [31] (`code2vec`) and Guo et al. [32] (`GraphCodeBERT`) embed code structure into dense vectors; HyperVec achieves offline zero-LLM similarity via 64-dim SQ8 structural vectors. Untch et al. [33] introduce mutant schemata to amortize compilation cost, while Tofte and Talpin [34] and Choi et al. [35] formalize stack-of-regions memory and escape analysis for static loop-allocation soundness.
13. **SIMD Bitsets & `FastRange`:** Lemire and Boytsov [36] vectorize integer decoding. Chambi et al. [37] and Lemire et al. [38] introduce Roaring bitsets, and Lemire et al. [39] introduce Stream VByte. Lemire [40] removes modulo division via `FastRange`.
14. **SIMD Parsing & Bidirectional Search:** Langdale and Lemire [41] (`simdjson`), Lemire [42] (`fast_float`), and Keiser and Lemire [43] accelerate parsing. Holte et al. [44] formalize Pohl MM search. Newman and Girvan [45], Traag et al. [46] (Leiden), and Welford [47] ground debt modularity and online variance.

---

## 3. Core Architectural Primitives

HyperVec does not depend on one programming language. Any tool writing typed edges into SQLite can adopt it. In `prpl-lang`, two verified primitives power the system.

1. **Embedded 3-Table `UUIDv7` SQLite Hypergraph** (`crates/prpl-query/src/graph.rs`, `crates/prpl-query/src/sqlite_store/`):
   - Table `nodes(id, key)` stores unique typed keys (`file:`, `fn:`, `crate:`, `mut_id:`, `obs:unobserved`).
   - Table `edges(id, samples, total_ns)` stores weighted hyperedges with execution counts and timing.
   - Table `incidence(edge_id, node_id, position)` links each edge to an ordered node tuple.
   - Index `incidence_by_node(node_id, edge_id)` makes reverse traversals fast.
   - Incremental delta scanning checks `3,191` files across 10 languages in `350 ms` (`v1.0.0` baseline, `3,151` skipped).
2. **Deterministic SQ8 Quantization & Vector Kernel** (`crates/prpl-query/src/vector_embed.rs`, `crates/prpl-backend-c11/c_src/std_array_sq8.c`):
   - **SQ8 quantization** maps each decimal in $[-1, 1]$ to one signed 8-bit integer in $[-127, 127]$.
   - Each 64-dim vector takes `64` bytes instead of `256` bytes for 32-bit floats.
   - The C11 runtime also executes AVX2 integer dot products (`dot_i8`) with zero heap allocation.

---

## 4. Mathematical Model & Plain-Language Walkthroughs

Every formula below pairs compact math with a plain-language definition and a concrete numerical walkthrough.

### 4.1 Typed Ordered Hypergraph

A **hypergraph** lets one edge connect any number of nodes in a fixed order:

$$H = (V, E, \iota, w)$$

- $V$ is the set of `UUIDv7` nodes (`107,278` nodes in `v1.0.3`; `61,170` in `v1.0.0` baseline).
- Each node $v \in V$ has a typed key $\kappa(v)$ such as `fn:crates/prpl-diag/src/lib.rs::error`.
- $E$ is the set of `UUIDv7` hyperedges (`108,577` edges in `v1.0.3`; `117,454` in `v1.0.0` baseline).
- $\iota: E \to V^+$ maps each edge to an ordered tuple $(v_0, \dots, v_{k-1})$.
- Position $0$ holds the edge kind (`idx:dep`, `idx:c11_sink`, `idx:branch`, or `run:fuzz_trace`).
- $w: E \to \mathbb{N} \times \mathbb{N}$ records `(samples, total_ns)` for profiling and coverage weight.

**Plain-language example:** One `idx:c11_sink` edge links four nodes in order: `[idx:c11_sink, file:std_db.c, sink:memcpy, line:142]`.

### 4.2 Deterministic Offline Feature Map

Build and security gates forbid cloud LLMs. HyperVec computes a fixed 64-number vector $\phi(v) \in \mathbb{R}^{64}$ offline for every function $v$:

$$\phi(v) = \frac{\psi(v)}{\|\psi(v)\|_2}, \quad \psi(v) = \left[\psi_{\text{ast}}(v) \;\|\; \psi_{\text{metric}}(v) \;\|\; \psi_{\text{risk}}(v)\right] \in \mathbb{R}^d$$

**Plain-language walkthrough:** First, join three fixed feature blocks into one list $\psi(v)$. Next, divide by its Euclidean length $\|\psi(v)\|_2$ so every vector has unit length `1.0`.

1. **Token Sketch ($\psi_{\text{ast}} \in \mathbb{R}^{48}$):** Replace variable names with `ID` and numbers with `NUM`. Each 3-token window $g$ hashes into one bucket:
   $$\psi_{\text{ast}}[h(g) \bmod 48] \mathrel{+}= \operatorname{sgn}(g) \in \{-1, +1\}$$
   Similar control flow hits matching buckets even after renaming variables.
2. **Complexity Metrics ($\psi_{\text{metric}} \in \mathbb{R}^{8}$):** Eight bounded log ratios store `LOC`, `CC`, nesting, allocations, calls, loops, fan-in, and fan-out.
3. **Security & Mutation Signals ($\psi_{\text{risk}} \in \mathbb{R}^{8}$):** Eight flags track C11 sinks, `idx:env_read`, `idx:security`, `non_rewindable` loops, crate depth, and survival rate.

### 4.3 SQ8 Quantization and Exact Error Bound

Because $\phi(v)$ has unit length, every entry $v_i$ lies in $[-1, 1]$. Multiply by `127`, round to an integer, and divide by `127` to recover $\hat{v}_i$:

$$q_i = \operatorname{clamp}\!\left(\operatorname{round}(127 \cdot v_i),\, -127,\, 127\right) \in \mathbb{Z} \cap [-127, 127], \qquad \hat{v}_i = \frac{q_i}{127}$$

**Plain-language walkthrough:** Rounding changes any entry by at most half a step, $\epsilon = 1/254 \approx 0.00394$. By the **Cauchy-Schwarz** inequality (dot product never exceeds the product of vector lengths):

$$\left|\hat{u}\cdot\hat{v} - u\cdot v\right| = \left|u\cdot e_v + e_u\cdot v + e_u\cdot e_v\right| \le 2\epsilon\sqrt{d} + \epsilon^2 d$$

- For $d = 64$: worst-case error is at most `0.06398 < 0.064`. Measured max on `prpl-lang` is `0.0171`.
- For $d = 128$: worst-case error is at most `0.09107 < 0.0911`.

### 4.4 Hybrid Retrieval and Complexity Bounds

The implemented `cosine_sq8` estimator computes **cosine similarity** from integer dot products and quantized L2 norms:

$$\widehat{\cos}_{\text{SQ8}}(q, v) = \frac{\sum_{i=0}^{d-1} q_i v_i}{\sqrt{\sum_{i=0}^{d-1} q_i^2}\,\sqrt{\sum_{i=0}^{d-1} v_i^2}}$$

It returns `0` when either quantized norm is zero. Rounding unit vectors to `[-127, 127]` causes unit-norm quantization drift (`0.991`–`1.013` squared length ratio). Dividing by the product of quantized L2 norms—not fixed $127^2$—corrects that drift and keeps scores in `[-1, 1]`.

**Plain-language walkthrough:** Multiply matching 8-bit integers, sum all 64 products, and divide by both quantized L2 norms. One single-query scan across `16,219` functions (`v1.0.0` baseline) takes `1.11 MiB` RAM in `< 0.15 ms`. Exhaustive all-pairs clone search evaluates $O(N^2)$ pairs and differs from single-query top-$k$ retrieval.

| Operation | Mechanism | Time Complexity | Measured `prpl-lang` Cost |
| :--- | :--- | :--- | :--- |
| Exact dependency closure | SQLite **recursive CTE** over `idx:dep` | $O(|V_{\text{crate}}| + |E_{\text{dep}}|)$ | `168` dep edges (`< 1 ms`) |
| Exact Type-1 / Type-2 clone lookup | SQLite B-tree on `nodes(key)` | $O(\log |V|)$ | `0` extra tables (`< 1 ms`) |
| Single-query SQ8 top-$k$ scan ($N \le 20\text{K}$) | Packed `int8` slice + `cosine_sq8` | $O(N \cdot d / 32)$ | `1.11 MiB` RAM (`< 0.15 ms`) |
| Exhaustive all-pairs clone search | Bounded-heap scan over all indexed functions | $O(N^2 \cdot d)$ | Exact full-corpus pair comparison |
| HNSW top-$k$ search ($N > 20\text{K}$) | Multi-layer neighbor graph | $O(\text{ef} \cdot M \cdot \log N)$ | `4.20 MiB` vectors + `3.8 MiB` links |
| Incremental file update | Re-embed changed files only | $O(\Delta)$ | `350 ms` (`v1.0.0` baseline: `3,191` files, `3,151` skipped) |

### 4.5 Pillar 1: Static Property Graph Fusion & Unit-Weight Laplacian Diffusion

Unexecuted branches stay in the hypergraph as `idx:branch` edges tagged `obs:unobserved`. Zhou et al. [13] and Feng et al. [12] define a general weighted hypergraph Laplacian with arbitrary edge weights $\mathbf{W}$. PRPL instead implements unit-weight incidence normalization ($\mathbf{W} = \mathbf{I}$) with an element-wise `[0, 1]` clamp (`propagate_risk`):

$$\mathbf{X}^{(k+1)} = \operatorname{clamp}_{[0,1]}\!\left((1 - \alpha)\mathbf{X}^{(0)} + \alpha \mathbf{D}_v^{-1/2}\mathbf{H}\mathbf{D}_e^{-1}\mathbf{H}^\top \mathbf{D}_v^{-1/2}\mathbf{X}^{(k)}\right)$$

Here $\mathbf{H}$ is the node-edge **incidence matrix** (table marking which nodes belong to each edge). $\mathbf{D}_v$ holds node degrees, $\mathbf{D}_e$ holds edge sizes, and $\alpha \in (0, 1)$ is the **damping factor**. Symmetric normalization can produce row sums above `1` on irregular star graphs, so the clamp enforces `[0, 1]` outputs.

**Concrete walkthrough:** A cold error branch starts at risk $x_0 = 0.0$. Its hot C11 neighbor gives $p = 0.80$. With $\alpha = 0.50$, one step gives $x_1 = 0.50(0.0) + 0.50(0.80) = 0.40$. Proof 05 proves bounded contraction under that non-expansive convex-aggregation model, not arbitrary unnormalized star-graph row sums.

### 4.6 Pillar 2: Closed-Loop Guided Fuzzer for Segfaults & Security

HyperVec combines hypergraph centrality (`idx:c11_sink`, `idx:security`, `idx:loop_leak`), diffused risk, and SQ8 anomaly scores to rank `obs:unobserved` edges:

$$\text{FuzzRank}(e) = \frac{c(e) + r_{\text{diff}}(e) + a_{\text{SQ8}}(e)}{3} \in [0, 1]$$

The runner generates fuzz targets for top-ranked cold edges and executes them [14]. Resulting coverage and crash traces ingest back as `run:fuzz_trace` edges, flipping weight from `0` to observed (`>= 1`). Diffusion then re-runs.

**Concrete walkthrough:** Suppose three cold edges hold total unobserved risk mass $M_0 = 2.10$, and the top target carries $r^* = 0.85$. After fuzzing covers that edge, its weight flips from `0` to `14`. Remaining unobserved risk mass drops strictly to $M_1 = 1.25 < 2.10$. If a crash fires, Proof 06 forces its priority into `[2.5, 3.5]`, blocking CI fail-closed.

### 4.7 Pillar 3: Temporal Graph Snapshots, Labeled-Edge Metric & Vector Drift

Across commits, a codebase forms a temporal hypergraph sequence $H_{t-1} \to H_t$. HyperVec computes a **labeled-edge symmetric-difference metric** over snapshot signature sets [15]. It pairs that structural delta with separate per-function **SQ8 Vector Drift** (angle shift between versions):

$$d_{\triangle}(H_{t-1}, H_t) = |V_{t-1} \triangle V_t| + |E_{t-1} \triangle E_t|, \qquad \Delta_v(t) = 1 - \widehat{\cos}_{\text{SQ8}}(\mathbf{q}_v^{(t-1)}, \mathbf{q}_v^{(t)}) \in [0, 2]$$

Here $\triangle$ denotes **symmetric difference** (items present in only one snapshot). This set metric ignores edge weights and multiplicities, and treats symbol renames as delete plus add. Per-function `cosine_sq8` drift tracks body changes separately across shared keys.

**Concrete walkthrough:** A commit edits `std_db.c`, adding `2` nodes and `3` `idx:c11_sink` edges while removing `1` edge. The symmetric-difference distance is `2 + 4 = 6`. If function `db_exec` shifts from cosine `1.00` to `0.82`, its drift is $\Delta_v(t) = 1 - 0.82 = 0.18$. Large $\Delta_v$ with new sink edges flags silent semantic drift. Proof 07 proves all four metric axioms and $\Delta_v \in [0, 2]$.

### 4.8 Pillar 4: Structural Graph-Intervention Reachability Impact

Refactoring or security containment removes or splits a target edge or node $e$. HyperVec's `impact` command computes **structural graph-intervention reachability impact** over the dependence graph [16], borrowing Pearl's graph-cut notation [17]. This measures deterministic graph reachability reduction, not statistical or probabilistic causal inference:

$$\mathcal{S}(e) = \frac{|\operatorname{Reach}(H)| - |\operatorname{Reach}(H \setminus \{e\})|}{|\operatorname{Reach}(H)|} \in [0, 1]$$

Here $\operatorname{Reach}(H)$ counts reachable dependency pairs before and after removing target $e$ from the graph.

**Concrete walkthrough:** Suppose `40` functions reach `file_window.c` C11 sinks ($|\operatorname{Reach}(H)| = 40$). Splitting one shared wrapper edge $e$ isolates `14` callers, leaving `26` reachable nodes. Reachability impact is $\mathcal{S}(e) = (40 - 26) / 40 = 0.35$. Higher $\mathcal{S}(e)$ ranks high-leverage modularization and security containment cuts. Proof 08 proves $\mathcal{S}(e) \in [0, 1]$, subgraph monotonicity, and $\mathcal{S}(e) > 0 \iff e$ is critical.

### 4.9 Pillar 5: $O(1)$ Predictable Memory, Complexity & Performance

HyperVec pairs static analysis with `prpl-lang`'s bounded-memory runtime guarantees:

- **$O(\Delta)$ Incremental Indexing:** Only SHA-changed files re-parse and re-embed (`350 ms` on `3,191` `v1.0.0` baseline files; `3,151` skipped).
- **$O(1)$ Loop Scratch-Arena Rewind:** Compiler-checked `mem.limit` budgets rewind per-iteration scratch arenas in constant time. Recursive CTEs (`idx:loop_leak`) flag `non_rewindable` loops before release.
- **Zero-Copy & Flat-Memory Primitives:** Packed-list binary search avoids $O(n)$ buffer copies (`1.475 ms` for `8,000` items). Flat-memory `map.set` sustains `100,000` updates in `5.425 ms` with flat RSS.

---

## 5. Proof-Carrying Incremental Computation

SQLite gives durable storage, while compiler and graph sweeps need low-latency execution and machine-checked trust. **Proof-Carrying Incremental Computation** extends HyperVec with four formally proved mechanisms. Each mechanism follows the same core law: fast projections accelerate work, while exact digests and certificates govern soundness.

### 5.1 Packed CSR Dual-Orientation Projection (Proof 09)

Incremental compiler queries [18], Adapton [19], and Differential Dataflow [20] show that demand-driven dirtying and early cutoff avoid redundant recomputation. HyperVec builds a disposable, revision-bound **Packed CSR** (`PackedCsrGraph`) projection in RAM from SQLite. It stores both `edge_to_node` and `node_to_edge` orientations over dense `u32` ordinals while preserving exact tuple positions.

$$G_{\text{CSR}}(r) \text{ accepted} \iff r_{\text{packed}} = r_{\text{db}}$$

Every read checks `db_revision` fail-closed. Any stale revision fails immediately, forcing a clean rebuild from SQLite. On `prpl-lang` (`benchmarks/hypergraph_csr_receipt.json`: `3,246` files, `107,278` nodes, `108,577` edges, `612,063` incidences), cold CSR builds take `308.03 ms`. Warm 5-sweep traversals run `5.71x` faster (`47.23 ms` vs `269.44 ms` SQLite) with exact topology parity. Packed CSR uses `11.92 MiB` payload RAM (`55.27 MiB` with ID maps) and applies 100 delta updates in `23.69 µs`. Proof 09 (`unsat`) proves ordinal bijectivity, dual-orientation transpose equivalence, and fail-closed staleness rejection.

### 5.2 Typed 5-State Evidence Lattice & Merkle Snapshot Roots (Proof 10)

Build Systems à la Carte [21] formalizes verifying traces (`VT`) so cached builds remain sound across dependency changes. HyperVec generalizes verifying traces into a 5-state typed **Evidence Lattice** paired with `EvidenceReceipt`:

$$\text{PROVED}\,(4) > \text{BOUNDED}\,(3) > \text{TESTED}\,(2) > \text{UNKNOWN}\,(1) > \text{FAILED}\,(0)$$

Each `EvidenceReceipt` hashes the verifier, policy, environment, and toolchain digests alongside the observed evidence level. Any digest mismatch invalidates the cached receipt fail-closed and downgrades effective evidence to `UNKNOWN`. A gate requiring `PROVED` can never be authorized by `BOUNDED`, `TESTED`, `UNKNOWN`, or `FAILED`. Immutable graph snapshots also bind deterministic SHA-256 **Merkle roots** over sorted edges and vectors. Proof 10 (`unsat`) proves strict gate dominance, meet non-inflation, and digest-mismatch invalidation.

### 5.3 SQ8 Vector Dictionary Interning (Proof 11)

Large polyglot repositories contain many structurally identical 64-byte SQ8 vectors across wrappers and generated boilerplate. HyperVec deduplicates identical SQ8 vectors into a content-addressed representation dictionary with `(node_id, key, body_t2_hash)` postings.

$$\operatorname{dict}(\operatorname{intern}(q)) = q, \qquad \widehat{\cos}_{\text{SQ8}}(\operatorname{dict}(r_a), \operatorname{dict}(r_c)) = \widehat{\cos}_{\text{SQ8}}(q_a, q_c)$$

All-pairs Type-3 clone search scores each unique dictionary pair once, then expands matching postings into distinct node pairs. Two distinct nodes (`node_id_a != node_id_b`) sharing one quantized vector stay distinct in expanded output. In `benchmarks/hypervec_clones_receipt.json`, `16,783` functions collapse to `15,537` unique vectors (`92.58%`) and `15,194` unique T2 hashes. Exhaustive all-pairs search takes `1,482.3 ms` (`truncated: false`); incremental scans take `26.07 ms` (1 fn, `56.9x`) or `29.99 ms` (10 fns, `49.4x`). In `benchmarks/vector_db/scale_recall_receipt.json`, C11-native SQ8 search reaches `recall@10 = 1.0` at `N = 1k / 10k / 100k` (`p50 = 0.357 / 2.586 / 23.376 ms`, RSS `15.1 / 25.3 / 123.9 MB`). Proof 11 (`unsat`) proves exact score preservation and distinct identity preservation.

### 5.4 Proof-Carrying Optimization (Proof 12)

Compiler optimizations draw on Proof-Carrying Code [22], verified translation validators [23], Alive2 [10], and equality saturation (`egg` [24], `egglog` [25]). Memory reuse and resource bounds draw on Perceus [26] and amortized polynomial potential analysis [27]. Unifying relational hypergraph queries with proof-carrying rewrites lets `prpl-opt` validate every pass locally.

$$\operatorname{select}(I_{\text{orig}}, I_{\text{cand}}, L) = I_{\text{cand}} \text{ if } L = \text{PROVED}, \quad \text{else } I_{\text{orig}}$$

In `crates/prpl-opt/src/pco.rs`, each loop arena-rewind, bounds-check elision, or stream-fusion rewrite carries a typed `EvidenceLevel` certificate. The pass emits the candidate rewrite only when certified `PROVED`. Any `BOUNDED`, `TESTED`, `UNKNOWN`, or `FAILED` certificate forces a fail-closed fallback to validated IR. Proof 12 (`unsat`) proves that no unproved rewrite is ever selected.

### 5.5 Unified Hypergraph + HyperVec Multi-Domain Program Analysis (Proof 13)

Most repositories run SAST, memory leak checking, clone detection, mutation analysis, and spec traceability as five disconnected tools. Each tool re-parses the codebase and builds its own graph. HyperVec unifies all five domains into an extensible **Shared-Context Strategy Registry & Pipeline** (`prpl graph analyze`) governed by a typed TOML configuration (`AnalysisConfig`):

- **Shared Memoized `AnalysisContext`:** Projects `SQLite` into one `PackedCsrGraph` and loads `node_vectors` SQ8 embeddings once. It also builds file, function, call, and token maps once. Every strategy borrows `&AnalysisContext` with zero redundant queries or rebuilds.
- **Pluggable `AnalysisStrategy` + `AnalysisRegistry` + `AnalysisPipeline`:** Each domain implements `AnalysisStrategy` (`id`, `domain`, `evaluate(&AnalysisContext, &AnalysisConfig)`). Adding a new domain requires one trait implementation and one registration. Core pipeline code stays unchanged.
- **TOML-Driven `AnalysisConfig`:** Thresholds, enabled domains, severity gates, and custom sinks load from `[analysis]` in `pkg.toml` or a config file.

Five built-in strategies ship in the default registry:

1. **SAST / CxAST & STRIDE Traceability (`sast_cxast`):** Builds on Code Property Graphs [28] and Soufflé [29, 30]. It traces `idx:security`, `idx:env_read`, `idx:c11_sink`, and `idx:dep` over Packed CSR. It also checks `unsafe_code = "forbid"` and verifies every `idx:stride` test link.
2. **Memory & Loop-Leak Analysis (`memory_leaks`):** Builds on region memory [34] and escape analysis [35]. CSR BFS walks `idx:loop_rewind_status`, `idx:call_in_loop`, `idx:fn_call`, and `idx:fn_alloc` in RAM. It flags transitive non-rewinding loop leaks, allocation hotspots, and C11 memory sinks.
3. **Performance & HyperVec Clone Detection (`perf_clones`):** Combines `idx:fn`/`idx:decl_raw` hotspots and `idx:fn_call` fan-out with offline 64-dim SQ8 clone detection. This gives a zero-LLM counterpart to `code2vec` [31] and `GraphCodeBERT` [32]. The analyzer groups vectors by dominant dimensions up to $B_{\max} = 40$ per bucket, then verifies `cosine_sq8 >= min_clone_similarity`.
4. **Pre-Mutation Unit-Test Gap Detection (`mutant_test_gaps`):** Draws on mutant schemata [33] and mutation surveys [7]. It aggregates `idx:mut_site` edges per production Rust and PRPL file. It flags untested files (`mut_sites > 0`, zero linked tests) in `< 100 ms` before `cargo-mutastic` runs.
5. **OpenSpec Requirement Traceability (`spec_traceability`):** Scans configured Markdown spec directories (`openspec/specs`, `specs`, `docs/requirements`). It maps requirement keywords to pre-indexed code and test tokens in `AnalysisContext` and reports coverage.

**Theorem 13 (Unified Strategy-Pipeline Soundness & Bounded Work).** Let `AnalysisContext` construct one dual-orientation Packed CSR projection $G_{\text{CSR}}(r_{\text{csr}})$ of SQLite revision $r_{\text{db}}$. Under the fail-closed severity order $\text{Critical}\,(4) > \text{High}\,(3) > \text{Medium}\,(2) > \text{Low}\,(1) > \text{Info}\,(0)$ and any configured threshold $T_{\text{high}} \ge 1$:
1. *(Shared-Context Revision Lock)* `AnalysisContext` builds the CSR once and rejects any stale projection ($r_{\text{csr}} \ne r_{\text{db}}$) fail-closed before any strategy runs.
2. *(Exact Dominance)* Every exact `Critical`/`High` structural defect strictly dominates every `HyperVec` clone advisory (`Low`/`Info`): $\operatorname{rank}(f_{\text{exact}}) > \operatorname{rank}(f_{\text{vec}})$.
3. *(Pre-Mutation Completeness)* Any untested production file with $m > 0$ mutable sites emits `untested_mutable_file`. Severity is `High` iff $m \ge T_{\text{high}}$, and `Medium` otherwise.
4. *(Monotone Spec Coverage)* Scaled requirement coverage $\lfloor 1000 \cdot R_{\text{linked}} / R_{\text{total}} \rfloor$ stays in $[0, 1000]$ and never decreases when linking an unlinked requirement.
5. *(Bounded Bucket Work)* With bucket cap $B_{\max} = 40$, pairwise SQ8 verification performs at most $\binom{40}{2} = 780$ comparisons per bucket.
6. *(Additive Strategy Composition)* Enabling more registered strategies never suppresses exact findings emitted by existing strategies.

**Proof Sketch.** Encoded in `QF_NIA` as `formal/smt/19_unified_multi_domain_analysis_soundness.smt2` (`proofs/13_unified_multi_domain_analysis_soundness.smt2`). Z3 4.13.4 proves the negation unsatisfiable (`unsat`, `0.02 s`).

### 5.6 High-Throughput SQLite Storage, Rolling Migrations & Monorepo Scale (Proofs 14 & 15)

Large repositories stress SQLite scans, schema upgrades, and test loops. HyperVec adds four storage and execution layers under the same fail-closed law:

- **$O(1)$ BLOB Range Seeks, Keyset Pagination & Batched Writes:** `QueryFactory` and `SqliteStorageConfig` replace `LIKE` scans with exact `[lo, hi)` bounds. `KeysetCursor` and `KeysetPage<T>` stream bounded pages in $O(\text{page\_size})$ RAM without `OFFSET` skips. `HypergraphBatchWriter` runs under `#![forbid(unsafe_code)]` and commits multi-edge batches atomically inside `BEGIN IMMEDIATE` WAL transactions.
- **Backend-Agnostic Rolling Migrations & Portable `.prplg` Snapshots:** `MigrationBackend` and `GraphSnapshotBackend` decouple schema upgrades and export logic from SQLite internals. `MigrationKind::{Rolling, OneOff}` ties each upgrade step to `lang_version` with clean-sheet and in-place parity. Portable `.prplg` snapshots wrap a deterministic 112-byte binary header around a `gzip` payload and SHA-256 digest.
- **Shift-Left Closure-Cached Testing:** `prpl graph test-crates` computes exact `idx:dep` impact sets so CI tests only affected crates. `prpl test --cached` keys test receipts on closure digests across VM, C11, LLVM, and `Cranelift` backends.
- **100M LoC Monorepo Scale Architecture:** Above 10M LoC, `prpl-query` federates storage into 64 deterministic package shards plus one global `catalog.sqlite`. Each shard stays near `350 MB` with 4-level integer B-trees and background passive WAL checkpoints. This topology enforces bounded process RSS `<= 512 MiB` and `< 100 ms` incremental edit latency.

**Theorem 14 (Keyset Pagination, BLOB Range Bijection & Atomic WAL Visibility).** For ordered cursors $c_0 < c_1 < c_2$, prefix $p$, and WAL batch size $K > 0$:
1. *(Keyset Disjointness, Completeness & Termination)* Consecutive pages $(c_0, c_1]$ and $(c_1, c_2]$ stay disjoint, skip zero rows, and stop strictly.
2. *(BLOB Prefix Bijection)* Standard prefixes and `0xFF`-carry prefixes match `has_prefix(k, p)` iff $k \in [\text{lo}, \text{hi})$.
3. *(Atomic WAL Visibility)* Under `BEGIN IMMEDIATE`, no reader snapshot observes a partial batch ($0 < \text{visible} < K$).

**Proof Sketch.** Encoded in `ALL` as `formal/smt/20_sqlite_keyset_and_blob_range_soundness.smt2` (`proofs/14_sqlite_keyset_and_blob_range_soundness.smt2`). Z3 4.13.4 proves the negation unsatisfiable (`unsat`, `0.01 s`).

**Theorem 15 (Versioned Migration & Portable Snapshot Soundness).** For schema version $v \in [0, V_{\text{cur}}]$, counts $(N, E, I)$, and snapshot header checks:
1. *(Monotonicity, Idempotency & Future Rejection)* Migrations advance $v$ to $V_{\text{cur}}$, stay idempotent, and reject future $v > V_{\text{cur}}$ fail-closed.
2. *(Clean-Sheet / In-Place Equivalence)* In-place v1 upgrades match clean-sheet initialization in schema invariants and $(N, E, I)$ counts.
3. *(Lossless Round-Trip & Tamper Rejection)* Valid `.prplg` snapshots preserve $(N, E, I)$ losslessly. Bad magic, version, or SHA-256 aborts without mutation.
4. *(Cross-Version Upgrade Safety)* Importing older valid snapshots ($1 \le v < V_{\text{cur}}$) upgrades atomically to $V_{\text{cur}}$ with zero data loss.

**Proof Sketch.** Encoded in `QF_LIA` as `formal/smt/21_graph_migration_and_snapshot_soundness.smt2` (`proofs/15_graph_migration_and_snapshot_soundness.smt2`). Z3 4.13.4 proves the negation unsatisfiable (`unsat`, `0.01 s`).

### 5.7 Tiered $O(1)$-First Escalation & Bidirectional Typed-Hypergraph Witnesses (Theorems 16 & 19)

Unidirectional BFS expands too many vertices on deep call graphs. HyperVec escalates queries through three strict tiers over `PackedCsrGraph` (`crates/prpl-query/src/bidir_search.rs`).

- **Tier-0 $O(1)$ Pre-Filter:** `SccTopoIndex` and 128-bit `ReachBloomSummary` reject unreachable target pairs in constant time. Unreachable pairs never touch CSR adjacency lists.
- **Tier-1 / Tier-2 Bidirectional Search:** Reachable candidates run degree-balanced Pohl MM / bidirectional Dijkstra [44]. Forward and backward frontiers expand the smaller frontier first until meeting at distance $\mu \le d_f + d_b$.

**Theorem 16 (Bidirectional Witness Optimality & Tier-0 Soundness).** Let $d_f, d_b \ge 0$ be minimum frontier distances and $\mu \le d_f + d_b$ be the best meeting distance.
1. *(Shortest-Witness Optimality)* Any unexpanded path has length $p_f + p_b \ge d_f + d_b \ge \mu$. Stopping at $\mu \le d_f + d_b$ never misses a shorter witness.
2. *(Zero False Negatives)* Reachability implies a Bloom hit ($\text{reaches} \implies \text{bloom\_hit}$). Tier-0 rejection is strictly sound.

**Proof Sketch.** Encoded in `QF_LIA` as `proofs/22_bidir_search_and_tiered_o1.smt2`. Z3 4.13.4 returns `unsat` in `0.01 s`.

### 5.8 Centered `HyperVec` Geometry, Fault-Subspace Projection & SMT-Auditable Q16.16 GBDT (Theorems 17 & 18)

Raw uncentered SQ8 embeddings suffer from anisotropy. Common boilerplate shifts all vectors into one narrow cone, inflating cosine scores on Proof 04's blind-spot pair.

- **Stratified Welford Centering:** `crates/prpl-query/src/vector_geometry.rs` tracks per-stratum mean $\mu$ and variance $\sigma^2$ via Welford's algorithm [47] with Huber drift clamping. `centered_cosine_sq8` subtracts $\mu$ and applies a strict epsilon dead-zone guard ($\|\tilde{u}\|^2 < \epsilon^2 \implies \text{score} = 0$). Diagonal Mahalanobis residuals and fault-subspace projections ($u_f$) highlight anomalous code sites.
- **Pure-Rust Q16.16 GBDT Ranker:** `crates/prpl-query/src/gbdt_eval.rs` trains offline on `20,820+` `run:mutant` labels using pairwise differences $(x - h, |x - h|)$. Every Q16.16 heuristic output clamps strictly to `[65536, 131072]` (`[1.0, 2.0]`), preserving Proof 03 dominance. `prpl graph export-gbdt-smt` emits `QF_LIA` trees for independent Z3 audit.

**Theorem 17 & 18 (Dead-Zone Safety & GBDT Dominance Clamp).** In Q16.16 fixed-point arithmetic ($\text{SCALE} = 65536$):
1. *(Zero-Norm Dead-Zone)* When $\epsilon^2 > 0$ and $\text{norm\_sq} < \epsilon^2$, `centered_cosine_sq8` returns `0` without division by zero.
2. *(Strict Heuristic Clamp)* Clamped GBDT scores stay inside `[65536, 131072]`, never overlapping exact fault range `[2.5, 3.5]`.

**Proof Sketch.** Encoded in `QF_LIA` as `proofs/23_centered_cosine_gbdt_relu_norm.smt2`. Z3 4.13.4 returns `unsat` in `0.01 s`.

### 5.9 Deterministic `ReLU-Norm` Cross-Attention, Zero-PGO Cluster Layout, `< 10 ms` LSP & Debt Modularity (Theorems 20–22)

HyperVec extends structural vectors into codegen layout, editor advisories, and modular refactoring.

- **Deterministic `ReLU-Norm` Cross-Attention (`Q16.16`):** Non-negative weights $w_i = \max(0, s_i)$ replace floating-point softmax, guaranteeing bit-exact cross-platform sums with $0 \le w_i \le \sum_j w_j$ (`proofs/23_centered_cosine_gbdt_relu_norm.smt2`).
- **Zero-PGO Cluster Layout:** `CompilerMarkers` emits `cluster_id` and `idiom_mask` into PIR. C11 and LLVM place hot clusters (`cluster_id > 0`) in `.text.hot.c<id>` and cold code (`cluster_id == 0`) in `.text.cold` with `-ffunction-sections -Wl,--gc-sections`.
- **Incremental `< 10 ms` LSP Advisories:** `crates/prpl-lsp/src/advisory.rs` uses `SymbolFacets` early cutoff for zero work on comments. It emits cooldown-capped `HINT` diagnostics (`ADV001–ADV004`).
- **Modularity-Monotonic Debt (`prpl graph debt`):** `crates/prpl-query/src/debt.rs` computes Newman-Girvan $\Delta Q$ [45] and Leiden conductance $\phi$ [46]. It also tracks bloat $\beta$, mixing $\delta$, and cut ratio $\gamma$ from `[graph.debt]`.

**Theorem 20–22 (Hot/Cold Partitioning & SPLIT/JOIN Mutual Exclusion).** For every compiled function and module candidate:
1. *(Exact Section Partition)* Every function belongs to exactly one section: hot iff `cluster_id > 0`, cold iff `cluster_id == 0`.
2. *(Debt Action Mutual Exclusion)* `SPLIT` requires $\phi > \phi_{\max} \land \Delta Q > 0$, while `JOIN` requires $\phi \le \phi_{\max} \land \gamma > \gamma_{\max}$. Both never fire together.

**Proof Sketch.** Encoded in `QF_LIA` as `proofs/24_cluster_layout_and_debt_modularity.smt2`. Z3 4.13.4 returns `unsat` in `0.01 s`.

### 5.10 Lemire SIMD/Bitset, `FastRange`, Eisel-Lemire `fast_float` & Lossless Centered SQ8 Dot (Theorems 23–25)

Version `1.0.3` adopts eight data-parallel algorithms pioneered by Daniel Lemire and collaborators [36]–[43] across Rust and ISO C11 runtimes:

- **Branchless `FastRange` [40]:** Replaces 64-bit modulo with $\lfloor (x \cdot N) / 2^{64} \rfloor$ in LSH, Bloom filters, and shard routing (`prpl_fastrange64`).
- **Roaring Hybrid Bitsets & `blsr`/`tzcnt` [37], [38]:** `std_bits.c` replaces $O(64)$ loops with hardware `popcnt`/`clz`/`ctz` and SWAR fallbacks. Clearing the lowest set bit (`m & (m - 1)`) strictly decreases the mask to `0`.
- **Eisel-Lemire `fast_float` [42]:** `json_decimal.c` expands `prpl_inv_tens` to 651 entries ($q \in [-342, +308]$, `10.4 KiB`). A 2-ULP halfway guard falls back to `strtod` for bit-exact parsing.
- **`simdjson` & SIMD UTF-8 [41], [43]:** `std_data.c` and `std_frame_csv.c` run branchless quote-parity structural scanning. `rt_utf8.c` validates 64-byte ASCII blocks with `PRPL_FORCE_SCALAR` parity.
- **Lossless Centered SQ8 Dot [36], [39]:** Centered deltas $\delta \in [-255, 255]$ over $D = 64$ sum inside $[-4{,}161{,}600, +4{,}161{,}600]$. Sums fit losslessly in `int32_t` across scalar, AVX2, and ARM64 NEON.

**Theorem 23–25 (`FastRange64` Bounds, `blsr` Descent & Lossless SQ8 Accumulation).** For $x \in [0, 2^{64}-1]$, $N \in [1, 2^{64}-1]$, bitmask $m > 0$, and centered deltas $d_a, d_b \in [-255, 255]$:
1. *(FastRange64)* $0 \le \lfloor (x \cdot N) / 2^{64} \rfloor < N$.
2. *(Strict Bitset Termination)* Clearing any set bit $2^k \le m$ yields $0 \le m - 2^k < m$.
3. *(Zero Overflow)* $64 \cdot d_a \cdot d_b \in [-2^{31}, 2^{31}-1]$ always fits in signed 32-bit `int32_t`.

**Proof Sketch.** Encoded in `QF_NIA` as `proofs/25_fastrange_roaring_eisel_lemire_sq8.smt2`. Z3 4.13.4 returns `unsat` in `0.01 s`.

### 5.11 Requirements-Directed Regression Prevention & 100× SQLite Schema v2 / WAL CSR Sync

HyperVec enforces structural engineering invariants before CI runs via eight automated hypergraph gates and one requirements-closure gate (`prpl graph gates --strict`):

- **Requirements-Directed Closure (`gate_requirement_closure`):** Parses `# prpl-req-contract` blocks in `openspec/specs/*/spec.md` into `idx:req_inv`, `idx:req_own`, and `idx:inv_test`. Touched requirements fail closed without positive/negative tests, backend parity, and mutation kills. Gates report honest `EvidenceLevel` (`TESTED`/`BOUNDED`, never synthetic `PROVED`).
- **Eight Structural Gates:** Gates check IR wildcard exhaustiveness, security validator dominance, and canonical `EvidenceReceipt` authority. They also enforce 8-backend parity, embedded C11 `#ifdef` safety, CI SHA pins, `ChildGuard` spawns, and telemetry budgets.
- **SQLite Schema v2 & Federation:** `schema_v2.rs` adds 64-bit `INTEGER oid`, binary UUIDv7 BLOBs, hoisted `kind_id`, and `WITHOUT ROWID` incidence. `wal_sync.rs` applies $O(|\Delta|)$ commit deltas to `PackedCsrGraph` without rebuilds. `blob_vectors.rs` streams 64-byte SQ8 rows via `Blob::reopen`. `shard_federation.rs` federates 64 deterministic shards under `<= 512 MiB` peak RSS for 100M LoC monorepos.

### 5.12 Pluggable Language-Agnostic Hypergraph Policy Engine and Monotonic Assurance Ratchets

Hardcoded compiler gates cannot scale across evolving languages, targets, and security threats. HyperVec closes this architectural gap with a declarative, pluggable, language-agnostic **Hypergraph Policy Engine**. Operators add, remove, enable, disable, or scope any rule in a declarative policy registry without modifying compiler code.

#### Policy Algebra over Typed Hypergraphs

Each policy entry defines a deterministic tuple over the typed hypergraph $H$, quantized vectors $\mathbf{Q}$, and build receipts $\mathcal{R}$:

$$P = (\text{id},\; \text{domain},\; \text{lang\_scope},\; \text{evaluator},\; \text{mode},\; \text{stoppable},\; \text{baseline\_ref})$$

Here $\text{id}$ names the rule and $\text{domain}$ selects `security`, `formal`, `perf`, `arch`, `supply_chain`, or `release`. The field $\text{lang\_scope} \subseteq \mathcal{L} \cup \{\ast\}$ filters languages, backends, or pipeline artifacts. The field $\text{mode} \in \{\text{enforce}, \text{warn}, \text{audit}, \text{off}\}$ sets enforcement semantics, while $\text{stoppable} \in \mathbb{B}$ controls pipeline halting. An optional $\text{baseline\_ref}$ binds an immutable prior release receipt digest for monotonic regression checks.

Evaluation maps each active policy deterministically to a verdict, an evidence tier $\ell \in \mathcal{E}$, and a signed receipt:

$$\operatorname{eval}(P, H, \mathbf{Q}, \mathcal{R}) \to (v \in \{\text{PASS}, \text{WARN}, \text{FAIL}, \text{SKIP}\},\; \ell \in \mathcal{E},\; r_{\text{digest}})$$

A policy halts execution iff `mode` equals `enforce`, `stoppable` is `true`, and verdict equals `FAIL`:

$$\text{halt}(P) \iff (\text{mode}(P) = \text{enforce}) \land \text{stoppable}(P) \land (v = \text{FAIL})$$

Policies with `mode = off` skip evaluation with `SKIP`. Advisory or non-stoppable policies emit signed receipts without blocking builds.

#### Pluggable Evaluators (Zero Hardcoding)

The engine eliminates hardcoded checks by dispatching each policy to one of five pluggable evaluators:

- **`hql`:** Runs read-only `SELECT` and `WITH RECURSIVE ... AS MATERIALIZED` queries over eighteen SQL views. Views cover files, functions, edges, calls, imports, receipts, mutants, unit tests, STRIDE, formal proofs, clones, and parse failures. Six specialized views add `v_vectors`, `v_opt_candidates`, `v_c11_sinks`, `v_ir_matches`, `v_test_spawns`, and `v_fn_allocs`. Recursive call-chain queries trace multi-hop taint paths from handlers to sinks (`os.run`, `fs.read`) and enumerate deep hot-path optimization candidates. Joining `v_opt_candidates` with `v_vectors` ranks clone, fusion, and inlining targets directly inside the hypergraph. Planned views extend coverage to `v_hdl_sva`, `v_pkg_manifests`, and `v_taint_sinks`.
- **`prpl`:** Executes user-authored `.prpl` policy scripts inside the sandboxed PRPL VM (`sandbox_fs = true`) over read-only HQL rows and receipt JSON. Symlink escapes outside the policy pack root fail closed with `verdict = error`.
- **`metric_ratchet`:** Enforces monotonic non-regression against `baseline_ref` release receipts using exact `u128` basis points. Missing live metrics always fail closed with `error`. Lower-is-better metrics need $m_{\text{curr}} \le m_{\text{base}} \cdot (1 + \epsilon)$, and higher-is-better metrics need $m_{\text{curr}} \ge m_{\text{base}} - \epsilon$.
- **`pattern`:** Scans workspace files with zero hardcoded Rust check names. It enforces `O(1)` `query_plan_guard` checks, framing caps, conditional TLS guards, and LTO flags. It also enforces PQC trust-root pinning, fail-closed OTA paths, language compliance matrices, and `taint = "off"` meta-guards.
- **`external_plugin`:** Stays disabled by default for untrusted packs and requires explicit `--allow-plugins` opt-in. The runner rejects shell interpreters (`sh`, `bash`, `cmd`, `powershell`), strips environment secrets, and enforces strict timeouts.

#### Sandboxed Execution and Injection Hardening

Every `hql` query passes through a four-layer read-only defense before execution:

1. **Lexical SQL validator:** Strips comments and string literals and rejects stacked statements (`;`). It blocks `INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`, `ATTACH`, `PRAGMA`, and `LOAD_EXTENSION`.
2. **Read-only handle:** Opens `SQLITE_OPEN_READ_ONLY` connections and enforces `PRAGMA query_only = ON`.
3. **Engine statement check:** Rejects any prepared statement where `SQLite` reports `stmt.readonly() == false`.
4. **Bounded VM budget:** Installs a `progress_handler` step cap so recursive queries cannot exhaust CPU or memory.

File and script evaluators canonicalize paths against workspace and pack roots, rejecting `..` traversal and symlink escapes fail closed.

#### Language-Agnostic Governance

Every frontend lowers source units into the same 3-table UUIDv7 hypergraph schema. One declarative registry therefore governs polyglot repositories and CI pipelines without compiler changes:

| Language / Scope | Policy ID | Evaluator | Mode / Stoppable | Governed Invariant |
| :--- | :--- | :--- | :--- | :--- |
| `prpl` | `ARCH-ABI-PARITY` | `StaticInvariant` | `enforce` / `true` | 8-backend semantic and ABI parity |
| `rust` | `SEC-SPAWN-GUARD` | `GraphQuery` | `enforce` / `true` | All subprocess spawns traverse `ChildGuard` |
| `c11` | `SEC-C11-SINK` | `GraphQuery` | `enforce` / `true` | Boundary sinks dominate bounds and arena checks |
| `systemverilog` | `FORMAL-SV-NONVAC` | `StaticInvariant` | `enforce` / `true` | Synthesis and SVA assertions pass non-vacuity |
| `python` | `PERF-RSS-RATCHET` | `MetricRatchet` | `enforce` / `true` | Tooling RSS non-regression vs prior release |
| `ci,packaging` | `SUP-SHA-PIN` | `ExternalPlugin` | `enforce` / `true` | Full 40-hex commit SHA pins and SBOM receipts |

Supporting a new language requires only a parser adapter and declarative registry entries.

#### Empirical Regression Case Studies and Related Work

Every built-in policy pack encodes real regressions caught and fixed during `prpl-lang` qualification. The repository ships `12` default packs plus `1` experiment overlay (`115` unique rules, `233/233` bidirectional pass and violation fixtures):

- **IR soundness (`OPT-IR-001`):** Catches `_ => {}` wildcards after `collect_mutated_vars` skipped `While` and `Forever` nodes.
- **Memory bloat (`MEM-001`, `MEM-OPT-001`):** Prevents `examples/gateway/server.prpl` conditional TLS from triggering a `3.13x` glibc RSS jump (`1,104` to `3,456 KiB`).
- **Compiler accuracy (`OPT-LTO-001`):** Preserves single-TU `-flto` so IEEE-754 subnormal `math.log(5e-324)` remains exact.
- **Process and `O(1)` bounds (`QUAL-SPAWN-001`, `O1-001`):** Stops `prpl-task` helper-process leaks (`385` spawns) and `SCAN incidence` regressions.
- **Security and HDL (`SEC-CHAIN-001`, `SEC-PQC-PIN-001`, `OPT-003`):** Catches multi-hop `titan_cli` taint chains, unpinned `ed25519+mldsa87` keys, and vacuous `1'b1` SVA fallbacks.

This design synthesizes five industry and academic foundations. Google Tricorder (Sadowski et al., ICSE 2015) motivates low-noise workflow-integrated analyzers. GitHub CodeQL and Meta Pysa inspire declarative call-chain and taint queries over typed code graphs. LLVM Optimization Remarks and Alive2 (Lopes et al., PLDI 2021) inform compiler optimization diagnostics and SMT soundness. AWS Cedar (Cutler et al., OOPSLA 2024) and OPA/Rego show formally analyzable, decoupled policy evaluation. NIST SP 800-218 (SSDF v1.1) and OpenSSF SLSA v1.0 anchor verifiable supply-chain receipts.

#### Threat-Model Closure (STRIDE to Stoppable Receipts)

The policy engine binds every STRIDE threat ID $t \in \mathcal{T}_{\text{STRIDE}}$ to stoppable policy IDs via `idx:threat_policy` hyperedges. A release achieves **Threat-Model Closure** iff every threat maps to a passing stoppable `enforce` receipt on $R_{\text{root}}$:

$$\forall t \in \mathcal{T}_{\text{STRIDE}},\; \exists P \in \mathcal{P}_{\text{reg}} : (t, P) \in E_{\text{threat}} \land \text{mode}(P) = \text{enforce} \land \text{stoppable}(P) \land v(P, R_{\text{root}}) = \text{PASS}$$

Unmapped threats, disabled stoppable controls, stale receipt digests, or `FAIL` verdicts fail closed before release publication.

---

## 6. Architecture & Schema Diagrams

### 6.1 Unified AST + Vector Hypergraph Architecture

```mermaid
flowchart TD
    SRC["Source Tree"] --> WALK["Incremental Delta Walker"]
```

### 6.2 3-Table Hypergraph + Optional SQ8 Vector Sidecar Schema

```mermaid
erDiagram
    NODES ||--o{ INCIDENCE : "node_id"
```

### 6.3 Six-Pillar Traversal & Fail-Closed Falsification Pipeline

```mermaid
flowchart LR
    CHG["Changed File"] --> DEP["Exact idx:dep Closure"]
```

### 6.4 RAM Footprint: `f32` vs `SQ8` Across Repository Scales

```mermaid
xychart-beta
    title "Vector RAM Footprint in MiB"
```

Each pair compares 32-bit floats (`f32`) against 8-bit `SQ8` vectors. `SQ8` reduces vector memory by `3.79x` to `3.88x` across every repository scale.

### 6.5 Closed-Loop HGNN Diffusion & Guided Fuzzer Pipeline (Pillars 1 & 2)

<!-- CHART:hgnn_fuzz_loop -->

### 6.6 Temporal Graph Drift & Structural Reachability Impact (Pillars 3 & 4)

<!-- CHART:temporal_causal -->

---

## 7. Empirical Evaluation on a Polyglot Compiler Repository (`prpl-lang`)

This section separates two evidence sets. First, `v1.0.3` release verification relies on dated, revision-locked JSON receipts checked into `benchmarks/`. Second, historical `v1.0.0` snapshots (`2026-12-28`) came from read-only SQL queries on local `target/qualification/prpl-hypergraph.sqlite`. Tracked `v1.0.3` receipts supersede those historical `v1.0.0` snapshots.

### 7.1 Hypergraph Inventory (`v1.0.3` Tracked Receipts vs Historical `v1.0.0` Snapshot)

Tracked `v1.0.3` receipts bind each headline inventory and performance figure to an exact timestamp and compiler digest:

- **`benchmarks/hypergraph_csr_receipt.json`** (`2026-12-29T19:48:13Z`, `compiler_sha256: 9eeb95d29348...f2a256bb`, `topology_checksum: c151eeae6193...8658fff3`): Records `3,246` files, `107,278` nodes, `108,577` edges, and `612,063` incidence rows (`5.64` mean arity). Cold CSR build takes `308.03 ms`, and warm 5-sweep runs `5.71x` faster (`47.23 ms` vs `269.44 ms`).
- **`benchmarks/hypervec_clones_receipt.json`** (`2026-12-29T19:48:13Z`, `compiler_sha256: 9eeb95d29348...f2a256bb`): Records `16,783` functions, `15,537` unique SQ8 vectors (`92.58%`), and `15,194` unique T2 hashes. All-pairs search takes `1,482.3 ms`, and 1-function incremental search takes `26.07 ms`.
- **`benchmarks/lang_bench_360/perf_receipt.json`** (`2027-01-01T08:50:00Z`, `prpl 1.0.0-alpha.8.9 (5769a3c9)`, `compiler_sha256: cdc9bbaf6d13...db4fb6c30`): Records `w1_cold_compile_ms = 2272.73 ms` (budget `3000.0 ms`) and `w5_cold_compile_ms = 624.88 ms` (`62,192 B`). Eight-thread `w4_shared_table` reaches `p99_ns = 101` (`verified = true`).
- **Live SQL reconstruction (`target/qualification/prpl-hypergraph.sqlite`, `420dd51a`):** SQL queries yield `174,261` nodes, `270,646` edges, and `1,254,205` incidences (`4.63` arity, `381.86 MiB`). Dated receipts and live queries supersede historical `v1.0.0` (`2026-12-28`, `8038d156`) totals.

| Metric | Tracked `v1.0.3` / Live `420dd51a` Value | Historical `v1.0.0` Snapshot (`2026-12-28`, superseded) | Provenance / Tracked Receipt or SQL Formula |
| :--- | ---: | ---: | :--- |
| Scanned source files | `3,246` files (`4,195` `file:` live) | `3,191` files (`350 ms` refresh, `3,151` skipped) | `benchmarks/hypergraph_csr_receipt.json` (`indexed_files`, `2026-12-29T19:48:13Z`); SQL `file:` count (`420dd51a`). |
| Total `UUIDv7` nodes | `107,278` nodes (`174,261` live) | `61,170` nodes (`27,747` `mut_id:`, `16,263` `fn:`, `3,191` `file:`) | `benchmarks/hypergraph_csr_receipt.json` (`nodes`, `2026-12-29T19:48:13Z`); SQL `COUNT(*) FROM nodes` (`420dd51a`). |
| Total `UUIDv7` hyperedges | `108,577` edges (`270,646` live) | `117,454` edges (`42,227` `idx:mut_site`, `14,027` `idx:fn`, `430` `idx:c11_sink`) | `benchmarks/hypergraph_csr_receipt.json` (`edges`, `2026-12-29T19:48:13Z`); SQL `COUNT(*) FROM edges` (`420dd51a`). |
| Total incidence rows | `612,063` rows (`1,254,205` live) | `647,743` rows (`5.51` mean arity) | `benchmarks/hypergraph_csr_receipt.json` (`incidence`, `2026-12-29T19:48:13Z`); SQL `COUNT(*) FROM incidence` (`420dd51a`). |
| Indexed functions / SQ8 vectors | `16,783` functions (`15,537` unique SQ8) | `16,263` `fn:` nodes (`16,219` SQ8 baseline) | `benchmarks/hypervec_clones_receipt.json` (`total_functions`, `unique_vectors`, `2026-12-29T19:48:13Z`). |
| Compiler / runtime perf gate | `w1 2272.73 ms`, `w5 624.88 ms`, `w4 p99 101 ns` | `n/a` (added in `v1.0.3`) | `benchmarks/lang_bench_360/perf_receipt.json` (`2027-01-01T08:50:00Z`, `5769a3c9`). |
| SQLite DB size | `381.86 MiB` + `0.0 MiB` WAL (`420dd51a`) | `165.55 MiB` + `3.95 MiB` WAL | Live `target/qualification/prpl-hypergraph.sqlite` (`stat` bytes, `2027-01-01`, `420dd51a`). |
| Workspace crates / `idx:dep` | `28` crates / `189` `idx:dep` (`0` Rust `unsafe`) | `26` crates / `168` `idx:dep` edges (`0` Rust `unsafe`) | Live SQL `crate:` and `position = 0` `idx:dep` query (`2027-01-01`, `420dd51a`). |
| External supply chain | `247` crates / `132` C11 files (`798` sinks) | `247` crates / `103` C11 files (`273` `Cargo.lock`, `430` sinks) | Live SQL `idx:ext_dep` / `idx:c11_sink` query (`2027-01-01`, `420dd51a`). |
| Indexed PRPL loops | `1,362` loops (`419` rewind, `17` bounded, `926` non-rewind) | `870` loops (`290` rewindable, `15` bounded, `565` non-rewindable) | Live SQL `idx:loop_rewind_status` query (`2027-01-01`, `420dd51a`). |
| Recorded mutation runs | `4,663` runs (`3,643` killed, `1,006` survived, `14` timeout) | `11,333` runs (`8,715` killed, `2,456` survived, `162` timeout) | Live SQL `run:mutant` query (`2027-01-01`, `420dd51a`). |
| STRIDE & formal proofs | `33` STRIDE / `182` formal (`22` `idx:env_read`, `10` `idx:security`, `46` `idx:contract`) | `26` STRIDE / `49` formal (`14` `idx:env_read`, `1` `idx:security`, `33` `idx:contract`) | Live SQL `position = 0` kind aggregation (`2027-01-01`, `420dd51a`). |

**Exact SQL Aggregation Formula (`target/qualification/prpl-hypergraph.sqlite`, read-only):** Operators reproduce live local counts with three read-only SQL queries. They compute table totals, mean arity, node-prefix counts, and position-0 edge-kind counts:

```sql
-- 1. Core table counts and mean edge arity
SELECT
  (SELECT COUNT(*) FROM nodes) AS nodes,
  (SELECT COUNT(*) FROM edges) AS edges,
  (SELECT COUNT(*) FROM incidence) AS incidence,
  ROUND(CAST((SELECT COUNT(*) FROM incidence) AS REAL)
      / MAX((SELECT COUNT(*) FROM edges), 1), 2) AS mean_arity;

-- 2. Node-key prefix counts (file:, fn:, mut_id:)
SELECT substr(CAST(key AS TEXT), 1, instr(CAST(key AS TEXT), ':')) AS prefix,
       COUNT(*) AS cnt
FROM nodes
WHERE instr(CAST(key AS TEXT), ':') > 0
GROUP BY prefix ORDER BY cnt DESC;

-- 3. Edge-kind counts at position 0 (idx:mut_site, idx:fn, idx:c11_sink, idx:dep, run:mutant, ...)
SELECT CAST(n.key AS TEXT) AS edge_kind, COUNT(*) AS cnt
FROM incidence i JOIN nodes n ON n.id = i.node_id
WHERE i.position = 0
GROUP BY edge_kind ORDER BY cnt DESC;
```

### 7.2 Clone Detection & SQ8 Quantization Accuracy (H1 & H4)

1. **Exact Type-1 PRPL Clones:** Querying `idx:decl_raw` by `fn_body:*` found `94` duplicate clusters (`215` declarations). Examples include `saxpy` in 5 files and `double` in 8 files.
2. **Exact Type-2 Rust Clones:** We extracted `4,354` non-test Rust functions (`>= 12` lines). **Alpha-normalized** (variable-renamed) hashing found `16` exact clusters (`43` functions):
   - `crates/prpl-query/src/pipeline.rs::{eval_expand, eval_type_sig, eval_type_body, ...}` (`5` identical 14-line wrappers).
   - `crates/prpl-diag/src/lib.rs::{error, warning, fault}` (`3` identical 20-line constructors).
   - `crates/prpl-expand/src/shake.rs::collect_named_refs` and `crates/prpl-check/src/soundness/layout.rs::collect_named_refs` (cross-crate duplicate).
3. **Type-3 Near-Duplicates & SQ8 Error:** We tested `94,830` function pairs at $d = 64$. Mean error was `0.0026`, and max error was `0.0171`. This sits `3.75x` tighter than the proved `0.064` bound.

<!-- CHART:sq8_error -->

### 7.3 Live Supply-Chain C11 Boundary Sink Distribution (H3)

Rust crates enforce `unsafe_code = "forbid"`, so memory-safety risk concentrates at C11 runtime boundaries. HyperVec indexes `247` external crates and `103` C11 sink files holding `430` sink edges. Eight core C11 files hold `97` of those `430` boundary sinks (`22.6%`).

<!-- CHART:c11_sinks -->

### 7.4 $O(1)$ Predictable Memory & Performance Benchmarks (Pillar 5)

| Benchmark Workload | Complexity / Memory Law | Measured `prpl-lang` Result | Verification Gate |
| :--- | :--- | :--- | :--- |
| Incremental HyperVec index + SQ8 | $O(\Delta)$ changed files | `350 ms` (`v1.0.0` baseline: `3,191` files, `3,151` skipped) | SHA-256 delta check |
| Loop scratch-arena rewind | $O(1)$ per iteration + `mem.limit` | `290` rewindable, `15` bounded loops | `idx:loop_leak` recursive CTE |
| Zero-copy packed-list search (8k items) | $O(\log n)$ vs $O(n)$ copy bug | `1.475 ms` (zero buffer copies) | Native benchmark suite |
| Flat-memory `map.set` (100k updates) | $O(1)$ amortized, flat RSS | `5.425 ms` (zero leak growth) | Native benchmark suite |
| X Algorithm feed ranker | Zero-GC arena throughput | `3.1x` 1T (`654` vs `210 feeds/s`); `3,574 feeds/s` 8T; `39.7 MiB` vs `254 MiB` Rust RSS | `benchmarks/x_algorithm_receipt.json` |
| Packed CSR warm sweep & delta | Dual-orientation `u32` CSR vs SQLite | `5.71x` warm sweep (`47.23 ms` vs `269.44 ms`); `308.03 ms` cold; `23.69 µs` delta; `11.92 MiB` payload (`55.27 MiB` total) | `benchmarks/hypergraph_csr_receipt.json` |
| SQ8 interned & incremental clones | Content-addressed SQ8 dictionary | `16,783` fns (`15,537` unique = `92.58%`); `1,482.3 ms` all-pairs; `26.07 ms` 1-fn (`56.9x`); `29.99 ms` 10-fn (`49.4x`) | `benchmarks/hypervec_clones_receipt.json` |
| C11 Vector DB scale recall (`dim = 32`) | Isolated `wait4` peak RSS | `recall@10 = 1.0` at `1k / 10k / 100k`; `p50 = 0.357 / 2.586 / 23.376 ms`; RSS `15.1 / 25.3 / 123.9 MB` | `benchmarks/vector_db/scale_recall_receipt.json` |

<!-- CHART:perf_o1_memory -->

### 7.5 Multi-Target Parity, Embedded WCET & Post-Quantum Cryptography

`prpl-lang` enforces the same proof-carrying, zero-GC discipline across GPU, embedded MCU, WebAssembly, and post-quantum targets:

| Subsystem / Standard | Compiler & Runtime Mechanism | Measured / Verified Result |
| :--- | :--- | :--- |
| **GPU Codegen** (`PTX 8.x`, `HIP`, `SPIR-V`, `WGSL`) | Pure `@gpu` kernel lowering with shared-memory / warp-shuffle intrinsics and static bounds verification | Cross-provider dispatch (`auto`, `cuda`, `hip`, `vulkan`, `cpu`) with bit-exact host fallback |
| **Embedded MCU** (`ARM Cortex-M`, `RISC-V32`) | Freestanding `no_std` C11 with `-fstack-usage` call-graph WCET proof, `chip-assurance.json` receipt, and PCO ledger | `17,844 B` (`thumb-freestanding-eabi`), `14,296 B` (`riscv32-freestanding-none`), `0` OS syscalls, unbounded recursion rejected statically |
| **Turing-Completeness Gate** (`6/6` Backends) | Universal Turing Machine + Rule 110 witnesses across VM, C11, LLVM, Browser WASM, `wasm-lite`, and MCU | `6/6` PASS with identical SHA-256 stdout digests (`991b45b62502`, `0b851ce734eb`, `9dbfe8855039`); `wasm-lite` binary `657 B` |
| **Post-Quantum Crypto** (`FIPS 202/203/204/205`) | Pure-MIT Rust + ISO C11 (`std/pqc`, `std/crypto`): SHA3/SHAKE, ML-KEM-768, ML-DSA-65, SLH-DSA-SHAKE-128f, RFC 8037 EdDSA JWT, RFC 7517 JWKS, PASETO v4 | Exact byte-for-byte `VM == C11 == LLVM` parity; `0` UBSan findings; ML-KEM-768 (`ek=1184 B`, `ct=1088 B`), ML-DSA-65 (`sig=3309 B`), SLH-DSA (`sig=13392 B`) |

### 7.6 Live Unified Multi-Domain Analysis Evaluation (`prpl graph analyze`)

We executed `target/debug/prpl graph analyze --json` on the live `prpl-lang` hypergraph (`127,466` nodes, `128,960` edges, `726,381` incidences, revision `127466:128960:01a2c4ac-6b02-7a5c-b91b-c7a02e088a16`). All five registered strategies shared one immutable `AnalysisContext` projection (debug build: `490 ms` combined strategy execution across all 5 domains).

| Strategy ID | Domain | Strategy Time (Debug) | Findings | Measured Breakdown & Key Observations |
| :--- | :--- | ---: | ---: | :--- |
| `sast_cxast` | **SAST / CxAST** | `17 ms` | `10` | `8` critical secret hits and `2` high env-to-sink paths. `26/26` STRIDE controls linked; `0` missing `unsafe_code = "forbid"`. |
| `memory_leaks` | **Memory** | `17 ms` | `14` | `6` high transitive loop allocation leaks (`usb_routes.prpl`, `release_plan.prpl`, `runtime_mutations.prpl`). `1` high alloc hotspot and `7` C11 memory sink hotspots. |
| `perf_clones` | **Performance** | `201 ms` | `76` | `25` high-complexity and `1` high-fan-out candidate (`12` callees). `25` Type-2 exact clusters and `25` Type-3 SQ8 clone pairs (`cos >= 0.92`). |
| `mutant_test_gaps` | **Mutant/Test Gaps** | `248 ms` | `25` | `25` high-severity untested production files (`>= 10` `idx:mut_site` edges, `0` linked unit tests), surfaced in `248 ms` before `cargo-mutastic` runs. |
| `spec_traceability` | **Spec Traceability** | `7 ms` | `2` | `203 / 204` requirements linked across `27` OpenSpec specs (`99.5%` coverage); `1` medium unlinked requirement + `1` info summary. |
| **Total (5 Strategies)** | **Unified Pass** | **`490 ms`** | **`127`** | Single `AnalysisContext` (`127,466` nodes, `128,960` edges, `726,381` incidences); zero redundant SQL queries across strategies. |

### 7.7 SQLite 100× Query, Storage & Closure-Cached Test Improvements

We measured SQLite storage, query, and cached-test upgrades on the live `prpl-lang` repository.

| Workload / Metric | Baseline | Upgraded | Measured Gain | Core Mechanism |
| :--- | --: | --: | --: | :--- |
| `gc_stale_edges` | `501.50 ms` | `0.014 ms` | **`35,821x`** | BLOB prefix range seek (`[lo, hi)`) |
| `delete_file_vectors` | `11.52 ms` | `0.012 ms` | **`960x`** | BLOB prefix range seek on `nodes(key)` |
| `crate_closure_digest` | Outer scan + `CAST LIKE` | `MATERIALIZED` CTE | Zero full scan | Starts from `deps` before `idx:file` |
| Cold `prpl graph index` | `10,119 ms` | `4,837 ms` | **`2.09x`** | `HypergraphBatchWriter` + `prepare_cached` |
| `prpl graph gates` | `185 ms` | `128 ms` | **`1.45x`** | Indexed bucket seeks + pruned joins |
| `prpl graph analyze` | `944 ms` | `610 ms` | **`1.55x`** | Shared `AnalysisContext` + tuned SQLite |
| Live SQLite DB size | `285 MB` | `224 MB` | **`-21.4%`** | Dropped shadowed `incidence_by_node` index |
| `prpl test --cached` (C11) | `224 ms` (cold) | `100 ms` (warm) | **`2.24x`** | Closure-digest receipt cache hit |

### 7.8 Version `1.0.3` Lemire Kernels, Compiler Internals & Annex H Corpus Benchmarks

Version `1.0.3` records checked-in performance baselines and matched cross-language harnesses under `benchmarks/`:

| Benchmark / Receipt | Mechanism Verified | Checked-In Evidence / Budget |
| :--- | :--- | :--- |
| Packed CSR (`benchmarks/hypergraph_csr_receipt.json`) | Dual-orientation `u32` CSR + WAL delta | `107,278` nodes, `108,577` edges, `612,063` incidences; `5.71x` warm sweep (`47.23 ms` vs `269.44 ms`); `23.69 µs` 100-edge delta |
| Interned SQ8 Clones (`benchmarks/hypervec_clones_receipt.json`) | Content-addressed SQ8 + SimHash pre-filter | `16,783` functions (`15,537` unique, `92.58%`); `26.07 ms` 1-fn (`56.9x`), `29.99 ms` 10-fn (`49.4x`) |
| Perf Telemetry Budgets (`benchmarks/perf_baselines.toml`) | Gate #8 regression cap (`<= 10%`) | `http_ping` (`850 ms` compile, `120 µs` latency, `16 MiB` RSS); `hypergraph_csr` (`15 ms`, `32 MiB` RSS); `etl_1brc` (`250 ms`, `64 MiB` RSS) |
| Annex H Compiler Harness (`benchmarks/hypergraph_compiler/`) | Matched C/Rust/Zig/PRPL kernels + 65k DAG planner | `stream_eager` `0.51x`, `stream_fused` `1.20x`, `graph_scan` `1.40x`, `graph_csr` `1.94x` vs C `-O3` (`320/320` parity); 65k DAG planner + `fault_probe.py` PCO checks |
| Hypergraph Policy Engine (`policies/*.toml`, `crates/prpl-query/src/policy/`) | 5 pluggable evaluators (`hql`, `prpl`, `metric_ratchet`, `pattern`, `external_plugin`) | `12` default packs + `1` overlay (`115` unique rules, `233/233` bidirectional pass/violation fixtures pass offline) |
| Systems Primitives FFI (`benchmarks/systems_primitives_ffi/`) | Borrow-only `prpl_view` ABI (`I8`/`U32`/`F32`/`I64`) | Zero-copy C/C++/Python/WASM harnesses against `reference/view.c` with fail-closed alignment/overlap/bounds checks |
| Lemire SIMD & Bitset Kernels (`std_bits.c`, `json_decimal.c`, `std_data.c`) | Hardware `popcnt`/`clz`/`ctz`, 651-entry Eisel-Lemire, `simdjson` Stage-1, SIMD UTF-8 | Bit-exact scalar/AVX2/NEON parity (`PRPL_FORCE_SCALAR`) with `>= 10x` bitset ops and `>= 5x` CSV float parsing |

<!-- CHART:lemire_simd_speedups -->

### 7.9 Cross-Repository Polyglot Agent Campaign (14 Audits Across 13 Codebases)

To test HyperVec outside `prpl-lang`, autonomous agents completed `14` audits across `13` repositories and `8` language ecosystems.
Target stacks covered `Python`, `Rust`, `Go`, `C11`, `JS/QML`, `Blood`, `CUDA`, and `Bash`.
Agents followed the [PRPL Hypergraph Optimization & Security Skill](https://github.com/thecharge/prpl-lang/blob/main/.agents/skills/prpl-hypergraph-opt-and-security/SKILL.md) (`.agents/skills/prpl-hypergraph-opt-and-security/SKILL.md`) in isolated `/tmp` clones.
Each run executed four steps: `prpl graph index`, `prpl graph query` hotspot triage, exact parity verification, and before/after benchmarking.
Pluggable NDJSON adapters (`go/ast`, a custom C `.blood` scanner, and `perf_leak_consistency`) extended indexing via `--allow-adapters` without recompiling `prpl`.

The first `10` shallow-clone audits indexed `22,064` source files spanning `462.97 MB` of code (GitHub Languages API).
The next `4` audits spanned `omarchy` (`#26278`, `#26294`), `blood`, and `sglang` across `11.98M+` LoC and `814` `bin/` scripts.
Every hotspot passed `100%` output parity checks before filing a reproducible upstream GitHub issue with a tested patch.

> **Non-Affiliation Disclaimer:** PRPL has no affiliation with, endorsement from, or sponsorship by any listed open-source project.
> All project names and trademarks belong to their respective owners.
> These public repositories serve solely as independent real-world benchmarks for the PRPL Hypergraph paper and guide.

| Repository | Language | Indexed / Scanned (Time) | Repo Size / LoC | Hypergraph View & Hotspot | Verified Speedup & Memory | Issue |
| :--- | :--- | ---: | ---: | :--- | :--- | :--- |
| `NVIDIA/SkillSpector` | Python | `588` (`21.8 s`) | `13.01 MB` | `v_opt_candidates` on `dependency_sources.py` (`1,071` lines; `14,186` nodes) | `19.6x`–`28.3x` Maven (`8.1x`–`11.3x` Poetry/Cargo) | [#1592](https://github.com/NVIDIA/SkillSpector/issues/1592) |
| `rust-lang/cargo` | Rust | `2,831` (`22.9 s`) | `11.45 MB` | `v_file_hotspots` + `v_opt_candidates` on `DependencyQueue::queue_finished` | `20.1x`–`40.2x` faster; flat bitset DP | [#18023](https://github.com/rust-lang/cargo/issues/18023) |
| `anchore/grype` | Go (adapter) | `1,434` (`15.8 s`) | `4.94 MB` | Go AST adapter (`13,301` edges) + `idx:nested_loop` on `advisories.matches` | `133.9x`–`419.0x` faster; `642x` fewer allocs | [#4114](https://github.com/anchore/grype/issues/4114) |
| `astral-sh/uv` | Rust | `1,383` (`131.7 s`) | `22.67 MB` | `v_opt_candidates` `#1` (`497` lines, `opt_score=677`) on `to_resolution_from_packages` | `16.8x`–`29.8x` median (`54.0x` min); `130/130` tests | [#24258](https://github.com/astral-sh/uv/issues/24258) |
| `redis/redis` | C11 | `1,061` (`64.5 s`) | `15.99 MB` | `v_file_hotspots` + `v_functions` on `unblockClientWaitingReplicas` | `25.7x`–`1,553.6x` faster `WAIT` unblock | [#16662](https://github.com/redis/redis/issues/16662) |
| `ollama/ollama` | Go (adapter) | `1,623` (`65.5 s`) | `18.29 MB` | Go AST adapter + `idx:loop_hotcall` on `specialTokens.overlapsContent` | `15.9x`–`179.0x` faster; `0 B/op`, `0` allocs | [#21222](https://github.com/ollama/ollama/issues/21222) |
| `vllm-project/vllm` | Python | `5,132` (`82.5 s`) | `134.91 MB` | `v_opt_candidates` on `escape_nested_quotes_in_strings` (`vllm/`) | `106.3x`–`5,498.8x` faster fallback | [#79567](https://github.com/vllm-project/vllm/issues/79567) |
| `pandas-dev/pandas` | Python | `2,099` (`5.1 s`) | `29.52 MB` | `v_file_hotspots` `#1` (`frame.py`, `opt_score=6679`) on `DataFrame.shift` | `12.6x`–`1,276.3x` faster; `3.0x` less peak RAM | [#73431](https://github.com/pandas-dev/pandas/issues/73431) |
| `biopython/biopython` | Python | `635` (`1.1 s`) | `25.25 MB` | `v_opt_candidates` on `Bio/Phylo/Consensus.py` (`Bio/`) | `27.5x`–`214.0x` faster; `3.11x` less peak RAM | [#5515](https://github.com/biopython/biopython/issues/5515) |
| `pytorch/pytorch` | Python | `5,278` (`10.8 s`) | `186.94 MB` | `v_opt_candidates` on `MemTracker._update_peak_stats` (`torch/`) | `13.4x`–`59.0x` faster; exact parity | [#212231](https://github.com/pytorch/pytorch/issues/212231) |
| `omacom/omarchy` | JS/QML (Go adapter) | `2,990` / `8,546` | `212,745` LoC | Go adapter + `v_opt_candidates` on `MenuModel.js` + `Menu.qml` | `10.1x`–`57.3x` faster; `416/416` exact parity. PR `#26288` confirmed `393,472 -> 512` reads (`768x` fewer) | [#26278](https://github.com/omacom/omarchy/issues/26278) |
| `anomalyco/blood` | Blood/C (C adapter) | `9,086` / `9,491` (`2.11 s`) | `6,236,473` LoC | Custom C `.blood` adapter on `pkg/mcp/http/server.blood` | `664x`–`56,991x` idle eviction (`53.0x` catalog, `35.2x` sweep). Cut ~200 MB/sweep allocs, compacted heap, fixed `400` TTL bug; `23/23` tests + `blood check`/`lint` | [#14876](https://github.com/anomalyco/blood/issues/14876) |
| `sgl-project/sglang` | Python/Rust/CUDA | `15,730` | `5,527,757` LoC | `perf_leak_consistency` adapter on `sgl-router/src/state/kv_events/tree.rs` (`HashTree::evict_lru`) | `5.4x`–`162.9x` (`9,722.6 ms -> 59.7 ms` at 50k nodes under `self.writer.lock()`); `45/45` parity tests | [#63964](https://github.com/sgl-project/sglang/issues/63964) |
| `omacom/omarchy` | Bash (`systemd`) | `814` `bin/` / `8,556` | `1,154,650` LoC | `bin/omarchy-system-sleep-facetimehd::camera_users` (`270bdffd`). Replaced `/proc/[0-9]*/fd/*` `readlink` fork loop with single `find ... -lname '/dev/video*' -print0` + bash `read` | `34.0x`–`471.6x` (`27,178 ms -> 57.6 ms` at 5k FDs; `80.5 ms` at 12.5k FDs). `readlink` forks `500 -> 0`, `cat` `2 -> 0`; `8/8` edge cases | [#26294](https://github.com/omacom/omarchy/issues/26294) |

Verified speedups span `5.4x` to `56,991x` across all `14` audits.
Memory and OS wins cut `200 MB/sweep`, `3.11x` peak RAM, `642x` allocs, and `500 -> 0` `readlink` forks.
Upstream maintainers validated `omacom/omarchy#26278` via PR `#26288` within two hours (`greptile` `5/5`).
The `omarchybot` ISO worker confirmed `393,472 -> 512` reads (`768x` fewer reads).
Lessons from these `14` audits also produced the reusable **Polyglot Leak, Quadratic-Loop & Consistency Detector** shipped in `prpl-lang`:

- **Adapter (`adapters/perf_leak_consistency.toml`):** Emits polyglot hypergraph edges for nested loops, loop allocations, lock-held scans, and state-before-validate ordering.
- **SQL Views (`adapters/views/perf_leak_consistency.sql`):** Exposes five temp views: `v_quad_loops`, `v_leak_risks`, `v_state_before_validate`, `v_nested_loop_calls`, and `v_lock_held_loops`.
- **Policy Pack (`policies/perf-leak-consistency.toml`):** Enforces all five detector views through `prpl graph policy check` without recompiling `prpl`.

These results confirm that HyperVec views, pluggable adapters, and policy packs generalize to large external polyglot repositories offline.

### 7.10 Assertion-Linked RIPR Mutation Proving & Unified 7-Domain Hypergraph Model

Blind vector pruning cannot safely skip mutation tests.
On `9,289` PRPL mutants, cosine-similarity pruning produced a `76.72%` false-negative rate, confirming Proof 04's soundness limit.
Linking AST, CFG, DFG, single-run traces, and test assertions into the hypergraph resolves this limit with formal soundness.

#### Sound 3-Way RIPR Partition & Z3 `5.5.0.0` Theorems

Over five canonical language-agnostic edge kinds (`ast:op`, `cfg:reach`, `dfg:flow`, `test:covers_input`, `test:asserts`), RIPR partitions mutants into three disjoint sets:

$$M = M_{\text{PROVEN\_KILLED}} \sqcup M_{\text{PROVEN\_SURVIVED}} \sqcup M_{\text{RESIDUAL}}$$

Z3 `5.5.0.0` verified four theorems across `12/12` `check-sat` obligations (`4 sat` witnesses and `8 unsat` soundness proofs):

| Theorem | Scope | Z3 Verification Guarantee |
| :--- | :--- | :--- |
| **Theorem 1** | `PROVEN_KILLED` soundness | Reachability, infection, injective DFG propagation, and assertion failure prove kills (`0%` false kills) |
| **Theorem 2A–2C** | `PROVEN_SURVIVED` soundness | Unreachable code (`2A`), non-infecting inputs (`2B`), or masked/unasserted outputs (`2C`) prove survival (`0%` false survivors) |
| **Theorem 3** | 3-way partition & Rice boundary | Kill and survival proofs never overlap; opaque FFI, mutable aliasing, and unbounded loops stay in $M_{\text{RESIDUAL}}$ |
| **Theorem 4** | Language-agnostic transportability | Isomorphic hypergraphs across `.rs`, `.py`, and `.prpl` produce identical verdicts with zero solver rewrites |

#### Empirical Validation Against Ground-Truth `cargo-mutastic`

We evaluated the RIPR prototype against ground-truth `cargo-mutastic` reports on `1,213` real mutants across five PRPL crates.
RIPR achieved **0.00% soundness error** (`0/16` false kills and `0/89` false survivors) in `199.3 ms` versus `254.36 s` for `cargo-mutastic`.

- **Full RIPR with 1-run input trace (`prpl-constants`, `11` mutants):** Decided **100.0%** (`81.8%` proven killed, `18.2%` proven survived, `0.0%` residual).
  Execution took `~509 ms` versus `4,485 ms` (**8.8x faster**) with zero mutant builds.
- **Static 5-crate baseline (`1,213` mutants):** Decided `1.3%` killed and `7.3%` survived, leaving `1,108` (`91.3%`) residual without operand traces.
  Of those residuals, `53.3%` need 1-run operand traces and `17.6%` need checked-coverage slicing.
  Only **15.3%** (`169` mutable-aliasing/FFI calls) sit on the true Rice boundary.
- **Cross-language parity (Theorem 4):** Lowering a 5-case benchmark from `.rs`, `.py`, and `.prpl` yielded `100%` identical Z3 verdicts.

#### Unified 7-Domain Language-Agnostic Hypergraph Model

One SQLite incidence hypergraph unifies **seven** software-engineering and assurance domains across all supported languages:

```mermaid
flowchart LR
    Src["Polyglot Frontends\n(PRPL, Rust, Python, Go, C11, TS, Blood)"] --> HG["Unified Incidence Hypergraph H\n(AST + CFG + DFG + Calls + Traces + Deps + Ratchets)"]
    HG --> D1["1. Mutations (RIPR)\nPROVEN_KILLED ⊔ PROVEN_SURVIVED ⊔ RESIDUAL"]
    HG --> D2["2. Security\nTaint, Guards, C11 Sinks, Skill & Bidi Audits"]
    HG --> D3["3. Vectors (HyperVec)\nVector-Void Triage, Clones, Residual Priority"]
    HG --> D4["4. Dependencies\nClosure Digests, graph-affected, SBOM/OpenVEX/CSAF"]
    HG --> D5["5. Optimizations\n5-View Polyglot Detector + PCO / Bounds / Fusion"]
    HG --> D6["6. Performance\nSame-or-Better Micro-Unit Ratchets (W1-W6, RPS, SQLite)"]
    HG --> D7["7. Builds & Sizes\nClosure Build DAG, .text.hot, Compile/Size Ratchets"]
```

| Domain | Shared Hypergraph Primitives | Formal Guarantee / Role |
| :--- | :--- | :--- |
| **1. Mutations** | `ast:op`, `cfg:reach`, `dfg:flow`, `test:covers_input`, `test:asserts` | Sound RIPR partition (`PROVEN_KILLED ⊔ PROVEN_SURVIVED ⊔ RESIDUAL`); only residuals run |
| **2. Security** | `cfg:reach`, `dfg:flow`, `idx:c11_sink`, `idx:skill_finding` | Source-to-sink taint/capability/guard reachability plus skill/agent and Bidi audits |
| **3. Vectors** | `node_vectors` (`HyperVec` SQ8 embeddings) | Vector-void triage, clone/hotspot ranking, and residual ordering (never replaces proof) |
| **4. Dependencies** | `idx:dep`, `idx:ext_dep`, `closure_digest` | Exact `graph-affected` invalidation plus auditable SBOM, OpenVEX, and CSAF provenance |
| **5. Optimizations** | `v_quad_loops`, `v_nested_loop_calls`, `v_lock_held_loops`, `v_leak_risks`, `v_state_before_validate` | Polyglot 5-view detector plus PCO, bounds elision, and stream fusion |
| **6. Performance** | `run:gate`, fixed-point micro-unit telemetry | Dynamic same-or-better monotonic ratchets across `W1`–`W6`, gateway RPS, and SQLite budgets |
| **7. Builds & Sizes** | `closure_digest` DAG, `.text.hot` clusters, size receipts | Incremental builds, feature dead-code stripping, and `W1`–`W6` compile/size ratchets |

---

## 8. Formal Verification (Machine-Checked Z3 Proofs)

We encode `25` core theorems in **SMT-LIB2** (a standard logic format for automated provers). Z3 (`4.13.4`, 64-bit) checks all `25` proofs (`24 unsat`, `1 sat`) in `0.27 s` total. Exact solver logs live in `proofs/VERIFICATION_LOG.txt`.

| Proof File | Logic | Plain-Language Property Verified | Z3 Result | Time |
| :--- | :--- | :--- | :---: | :---: |
| `01_sq8_quantization_error_bound.smt2` | `QF_NRA` | SQ8 rounding stays within `1/254`. Dot error stays below `0.064` ($d=64$) and `0.0911` ($d=128$). | **`unsat`** | `0.01 s` |
| `02_hypergraph_closure_monotonicity.smt2` | `UFLIA` | Adding vector links never changes **transitive closure** (all reachable nodes) over `idx:dep`. | **`unsat`** | `0.01 s` |
| `03_security_triage_fail_closed.smt2` | `QF_LRA` | **Fail-closed** triage always blocks exact faults and ranks them strictly above vector alerts. | **`unsat`** | `0.01 s` |
| `04_similarity_non_soundness_counterexample.smt2` | `QF_NRA` | Counterexample proves $\cos(u, v) = 0.9980 > 0.99$ can still have opposite safety verdicts. | **`sat`** | `0.01 s` |
| `05_hgnn_diffusion_contraction.smt2` | `QF_NRA` | Damped diffusion ($\alpha \in (0, 1)$) preserves `[0, 1]` bounds and contracts error under convex aggregation. | **`unsat`** | `0.01 s` |
| `06_fuzz_loop_coverage_monotonicity.smt2` | `QF_LIRA` | Fuzz trace ingestion strictly lowers unobserved high-risk mass; crashes strictly dominate heuristics. | **`unsat`** | `0.01 s` |
| `07_temporal_hed_vector_drift_metric.smt2` | `QF_LRA` | Labeled-edge symmetric-difference metric satisfies all four metric axioms; SQ8 drift stays in `[0, 2]`. | **`unsat`** | `0.01 s` |
| `08_causal_cut_sensitivity_bounds.smt2` | `QF_NRA` | Structural reachability impact $\mathcal{S}(e) \in [0, 1]$ is subgraph-monotonic and $> 0$ iff $e$ is critical. | **`unsat`** | `0.01 s` |
| `09_packed_csr_bijection_soundness.smt2` | `UFLIA` | Revision-matched dual CSR preserves `(edge, pos, node)` bijectively; stale revisions fail closed. | **`unsat`** | `0.01 s` |
| `10_evidence_lattice_fail_closed.smt2` | `QF_LIA` | 5-state evidence lattice enforces `PROVED` gate dominance; changed digests invalidate cached receipts. | **`unsat`** | `0.01 s` |
| `11_vector_interning_exact_equivalence.smt2` | `UFLRA` | SQ8 dictionary interning preserves exact cosine scores and distinct node pair identities. | **`unsat`** | `0.01 s` |
| `12_proof_carrying_opt_soundness.smt2` | `QF_LIA` | Proof-carrying optimization selects rewrites only on `PROVED`; lower levels fall back to original IR. | **`unsat`** | `0.01 s` |
| `13_unified_multi_domain_analysis_soundness.smt2` | `QF_NIA` | Unified analyzer enforces revision lock, exact dominance, pre-mutation gaps, monotone spec coverage, and bounded SQ8 work ($\le 780$ pairs/bucket). | **`unsat`** | `0.02 s` |
| `14_sqlite_keyset_and_blob_range_soundness.smt2` | `ALL` | Keyset pagination stays disjoint and complete; BLOB prefix bounds (including `0xFF` carry) are exact; WAL batches stay atomic. | **`unsat`** | `0.01 s` |
| `15_graph_migration_and_snapshot_soundness.smt2` | `QF_LIA` | Rolling migrations stay monotonic, idempotent, and clean-sheet equivalent; `.prplg` snapshots preserve counts and reject tampering fail-closed. | **`unsat`** | `0.01 s` |
| `16_async_reactor_safety.smt2` | `QF_LIA` | Async reactor worker pool enforces bounded concurrency, fiber wakeup monotonicity, and zero use-after-cancel. | **`unsat`** | `0.01 s` |
| `17_http_url_header_injection.smt2` | `QF_LIA` | HTTP URL/header parser rejects CR/LF injection and host-smuggling transitions fail-closed. | **`unsat`** | `0.01 s` |
| `18_cert_chain_and_expiry_soundness.smt2` | `QF_LIA` | Certificate chain verifier enforces strict validity windows, chain depth bounds, and fail-closed expiry rejection. | **`unsat`** | `0.01 s` |
| `19_unified_multi_domain_analysis_soundness.smt2` | `QF_NIA` | Upstream mirror of unified multi-domain analyzer revision lock and bounded SQ8 bucket work. | **`unsat`** | `0.02 s` |
| `20_sqlite_keyset_and_blob_range_soundness.smt2` | `ALL` | Upstream mirror of SQLite keyset pagination, BLOB prefix bijection, and atomic WAL visibility. | **`unsat`** | `0.01 s` |
| `21_graph_migration_and_snapshot_soundness.smt2` | `QF_LIA` | Upstream mirror of rolling migration monotonicity and `.prplg` snapshot tamper rejection. | **`unsat`** | `0.01 s` |
| `22_bidir_search_and_tiered_o1.smt2` | `QF_LIA` | Bidirectional meeting condition $\mu \le d_f + d_b$ proves shortest-witness optimality; Tier-0 Bloom has zero false negatives. | **`unsat`** | `0.01 s` |
| `23_centered_cosine_gbdt_relu_norm.smt2` | `QF_LIA` | Centered cosine dead-zone prevents division by zero; Q16.16 GBDT clamps inside `[1.0, 2.0]`; ReLU-Norm weights stay bounded. | **`unsat`** | `0.01 s` |
| `24_cluster_layout_and_debt_modularity.smt2` | `QF_LIA` | Hot/cold linker sections partition all functions disjointly; debt `SPLIT` and `JOIN` actions stay mutually exclusive. | **`unsat`** | `0.01 s` |
| `25_fastrange_roaring_eisel_lemire_sq8.smt2` | `QF_NIA` | `FastRange64` stays strictly in `[0, N)`; `blsr` clears strictly down to `0`; 64-dim centered SQ8 dot fits in `int32_t`. | **`unsat`** | `0.01 s` |

In addition to the `25/25` HyperVec proofs, `scripts/verify_formal.sh` checks two companion SMT suites in parallel:

- **Systems Primitives Suite (`formal/smt/systems_primitives/`, `55/55`):** Checks `51 unsat` safety theorems and `4 sat` counterexamples (`A01..G03`). Obligations cover view bounds, lease epochs, arena budgets, VNNI `i8` dots, framing quotas, and wire encoding.
- **Annex H Compiler Suite (`formal/smt/hypergraph_compiler/`, `47/47`):** Runs `15` upstream replay checks plus `32` new obligations (`H01..H09`, `S01..S11`, `G01..G12`: `25 unsat`, `7 sat`). It verifies compiler internals `P1..P10` including facet congruence, filter/map fusion, checked arithmetic, and CSR closure.
- **Combined Formal Gate (`scripts/verify_formal.sh`, `79.05 s`):** Checks `18/18` Alethe proofs (`0.89 s` vs `5.00 s` budget) and Alive2 (`11/2/8`). It also verifies `6/6` policy UNSAT, `5/5` SQLite UNSAT, and `9` Quint/Apalache specs.

### 8.1 Fail-Closed Triage Priority Separation (Proofs 03 & 06)

Proofs 03 and 06 enforce a strict gap between confirmed faults and heuristic alerts. Exact gate and fuzzer-crash scores lie in `[2.5, 3.5]`. Vector and unobserved fuzz alerts lie in `[1.0, 2.0]`. Heuristics can never suppress or outrank an exact fault.

<!-- CHART:triage_separation -->

### 8.2 Why Similarity Alone Cannot Prove Safety (Proof 04)

Proof 04 models `f_safe` with $u = [10, 8, 6, 5, 4, 3, 2, 1]$ and `f_segfault` with $v = [10, 8, 6, 5, 4, 3, 2, 0]$. They differ by one null-check guard. Z3 returns a concrete counterexample:

```text
dot_uv = 254.0, norm2_u = 255.0, norm2_v = 254.0
cos(u, v) = 254 / sqrt(255 * 254) = 0.998037 > 0.99
f_safe_is_memory_safe = true, f_segfault_is_memory_safe = false
```

Cosine similarity `0.9980` looks nearly identical, yet one function crashes. Exact checks must always remain final authority.

### 8.3 Four-Tier Evidence & Claim Classification

To prevent overclaiming, every formal proof and empirical result maps to one of four strict evidence tiers.

| Evidence Tier | Scope & Assumptions | Proofs (`01..25`) & Claims Mapped |
| :--- | :--- | :--- |
| **Tier 1: Proved Model Properties** | Machine-checked Z3 4.13.4 theorems under stated abstract assumptions (not full source-to-SMT refinement). | Proofs `01`–`15`: SQ8 bound, closure, triage, counterexample, diffusion, fuzzing, HED, cuts, CSR, evidence, interning, PCO, analysis, keyset, and migrations. Proofs `16`–`25`: async reactor, HTTP parsing, certs, bidirectional search, centered GBDT, hot/cold layout, debt exclusion, and `FastRange64`. Companion suites: `55` systems-primitive + `47` Annex H obligations. |
| **Tier 2: Implementation Refinement & Tests** | Concrete Rust/C11 algorithms verified by unit tests, property tests, and CLI regression checks. | `cosine_sq8` quantized-norm estimator (`vector_embed.rs`), unit-weight Laplacian clamp (`hypervec_analysis.rs`), and exhaustive interned clone scan (`vectors.rs`). `PackedCsrGraph` (`packed_csr.rs`), `EvidenceLevel` with Merkle snapshot roots (`evidence.rs`), and `prpl-opt` PCO ledger (`pco.rs`). Alpha-preserving Type-2 hashing, immutable snapshots, and NaN/unknown-subject fail-closed checks. |
| **Tier 3: Measured Corpus Behavior** | Offline JSON receipts on `prpl-lang` (`2026-12-28`); results depend on corpus size and indexer scope. | CSR (`hypergraph_csr_receipt.json`): `3,246` files, `107,278` nodes, `108,577` edges, `612,063` incidences, `308.03 ms` cold build, `23.69 µs` delta. Warm CSR sweeps run `5.71x` faster (`47.23 ms` vs `269.44 ms`), using `11.92 MiB` payload (`55.27 MiB` total). Clones (`hypervec_clones_receipt.json`): `16,783` fns (`15,537` unique, `92.58%`; `15,194` T2), `1,482.3 ms` all-pairs, `26.07 ms` (`56.9x`) or `29.99 ms` (`49.4x`) incremental. Vector DB (`scale_recall_receipt.json`): `N = 1k / 10k / 100k` achieves `recall@10 = 1.0`, `p50 = 0.357 / 2.586 / 23.376 ms`, RSS `15.1 / 25.3 / 123.9 MB`. X Algorithm (`x_algorithm_receipt.json`): `654 feeds/s` 1T (`3.1x` vs `210` Rust), `3,574 feeds/s` 8T, `39.7 MiB` vs `254 MiB` RSS. |
| **Tier 4: Future-Work Hypotheses** | Unproved architectural projections requiring larger corpora or live CI experiments. | HNSW scaling above `20,000` functions, live AFLGo/libFuzzer CI loops, cross-repo supply-chain transfer, and full Rust-to-SMT refinement proofs. |

---

## 9. Research Methodology & Proof Reproduction

Every metric, chart, and Z3 proof reproduces offline from `prpl-lang`. No external service or API key is required.

1. **Step 1 — Read-Only Hypergraph Inventory (H1–H6, P5):**
   Open `target/qualification/prpl-hypergraph.sqlite` read-only and count nodes, edges, and duplicate hashes:
   ```sql
   SELECT 'nodes', COUNT(*) FROM nodes
   UNION ALL SELECT 'edges', COUNT(*) FROM edges
   UNION ALL SELECT 'incidence', COUNT(*) FROM incidence;

   SELECT CAST(n.key AS TEXT) AS kind, COUNT(*) AS cnt
   FROM incidence i JOIN nodes n ON n.id = i.node_id
   WHERE i.position = 0 GROUP BY kind ORDER BY cnt DESC;
   ```
2. **Step 2 — 64-Dim SQ8 Clone & Error Check (H1, H4):**
   Extract `4,354` non-test Rust functions (`>= 12` lines) from `crates/`. Normalize identifiers to `ID` and numbers to `NUM`. Compute Type-2 hashes (`16` clusters, `43` functions) and 64-dim SQ8 vectors (`scale = 127.0`). Compare exact and SQ8 dot products across `94,830` pairs (`mean = 0.0026`, `max = 0.0171`).
3. **Step 3 — Supply-Chain & C11 Audit (H3, P4):**
   Run `prpl graph supply-chain` to verify `247` external crates and `103` C11 sink files (`430` edges). Confirm `unsafe_code = "forbid"` in `Cargo.toml` (`0` Rust `unsafe` hits).
4. **Step 4 — Machine-Checked SMT Proofs (Proofs 01–25):**
   Run `scripts/verify_formal.sh` or invoke Z3 (`4.13.4`, 64-bit) directly on all `25` files:
   ```bash
   for f in docs/research/hypergraph-vectors/proofs/*.smt2; do
     echo "=== $(basename "$f") ==="
     z3 "$f"
   done
   ```
   Proofs `01–03` and `05–25` return `unsat`. Proof `04` returns `sat` with `dot_uv = 254.0`.
5. **Step 5 — Publication Bundle & Integrity Check:**
   Run `python3 -B docs/research/hypergraph-vectors/publish_zenodo.py --build --dry-run`. This builds `PAPER.html`, `PAPER.pdf`, `SHA256SUMS.txt`, and `dist/hypervec-zenodo.zip` offline.

---

## 10. Reference Implementation (Implemented & Verified)

HyperVec is not a future proposal. It is implemented, integrated, and verified in `prpl-lang` today. Every module runs offline with zero external ML dependencies.

### 10.1 Live Verified Modules

| Module / Path | Implemented Responsibility | Live Verified Result |
| :--- | :--- | :--- |
| `crates/prpl-query/src/vector_embed.rs` | Deterministic 64-dim SQ8 quantizer (`scale = 127.0`) and alpha-normalized Type-2 SHA-256 hasher. | `0.0171` max SQ8 error vs `0.064` bound. |
| `crates/prpl-query/src/sqlite_store/vectors.rs` | `node_vectors` SQLite sidecar, SQ8 dictionary interning, top-$k$ scan, and temporal drift queries. | `16,783` fns (`15,537` unique, `92.58%`); `26.07 ms` 1-fn incremental (`56.9x`). |
| `crates/prpl-query/src/packed_csr.rs` | Revision-bound dual-orientation `PackedCsrGraph` projection with fail-closed staleness guard. | `5.71x` warm sweep (`47.23 ms` vs `269.44 ms`); `11.92 MiB` payload (`55.27 MiB` total); `23.69 µs` delta. |
| `crates/prpl-query/src/evidence.rs` | 5-state `EvidenceLevel` lattice, `EvidenceReceipt` digests, and immutable Merkle snapshot roots. | `PROVED` gates reject all lower levels. |
| `crates/prpl-opt/src/pco.rs` | Proof-carrying optimization ledger for loop rewind, bounds elision, and stream fusion. | Fail-closed fallback on `BOUNDED`/`UNKNOWN`/`FAILED`. |
| `crates/prpl-query/src/repo_index/metrics.rs` | Multi-language metrics, `idx:mut_site`, `idx:branch` cold edges, and `fn_struct_v1` vectors. | `16,263` functions (`v1.0.0`; `16,783` in `v1.0.3`) and `42,227` mutation sites. |
| `crates/prpl-query/src/repo_index/walker.rs` | $O(\Delta)$ file walker, `Cargo.lock` `idx:ext_dep`, and C11 `idx:c11_sink` extraction. | `350 ms` (`v1.0.0` baseline: `3,191` files, `3,151` skipped); `430` C11 sinks. |
| `crates/prpl-query/src/unified_analyzer/` | Shared-context `AnalysisContext`, TOML `AnalysisConfig`, `AnalysisStrategy` + `AnalysisRegistry` + `AnalysisPipeline`, and `evaluate_unified_gates`. | `5` strategies in `490 ms` (debug) over `127,466` nodes; `203/204` (`99.5%`) OpenSpec traceability; `7/7` unit + PRPL E2E tests pass. |
| `crates/prpl-cli/src/commands_graph.rs` | Live CLI: `prpl graph analyze`, `clones`, `supply-chain`, `triage`, diffusion ranking, and edge-cut queries. | Fail-closed `[2.5, 3.5]` faults dominate `[1.0, 2.0]` alerts; `--json`, `--strict`, `--domain`, `--strategy`, `--config`. |
| `crates/prpl-backend-c11/c_src/` | $O(1)$ scratch-arena rewind, `mem.limit`, zero-copy packed search, and flat-memory `map.set`. | `1.475 ms` 8k search; `5.425 ms` 100k `map.set`; `3.1x` 1T ranker (`654 feeds/s`); `100k` vector `recall@10 = 1.0`. |
| `docs/research/hypergraph-vectors/proofs/01..25*.smt2` + `scripts/verify_formal.sh` | Automated Z3 verification gate for all `25` HyperVec theorems plus companion suites. | `25/25` proofs pass (`24 unsat`, `1 sat`) in `0.27 s`; `55/55` systems + `47/47` Annex H pass. |
| `crates/prpl-query/src/{bidir_search,vector_geometry,gbdt_eval,debt,shard_federation}.rs` | Tier-0/Tier-2 Pohl MM search, centered Welford SQ8, Q16.16 GBDT, Newman-Girvan debt, and 64-shard federation. | Bit-exact Q16.16 inference, zero false-negative Bloom filter, and `<= 512 MiB` federated RSS. |
| `crates/prpl-query/src/sqlite_store/{schema_v2,wal_sync,blob_vectors}.rs` | Schema v2 `INTEGER oid`, $O(|\Delta|)$ WAL CSR sync, and zero-copy `Blob::reopen` vector I/O. | Bit-exact CSR delta parity and zero per-vector SQL VDBE overhead. |
| `crates/prpl-lsp/src/advisory.rs` | `SymbolFacets` early-cutoff `< 10 ms` LSP advisories (`ADV001–ADV004`). | Zero work on comment edits with cooldown-capped diagnostics. |
| `crates/prpl-query/src/policy/` + `policies/*.toml` | Pluggable 5-evaluator policy engine (`hql`, `prpl`, `metric_ratchet`, `pattern`, `external_plugin`). | `12` default packs + `1` overlay (`115` unique rules, `233/233` bidirectional fixtures pass). |

### 10.2 Explicit Non-Goals (Rejected by Formal Proof)

1. **Never use vectors as build cache keys.** Cache reuse requires exact SHA-256 `CacheMatrixKey` digests (H2).
2. **Never use vectors or diffusion to certify safety.** Proof 04 shows $\cos = 0.9980$ can hide a segfault (H3, H6).
3. **Never auto-waive equivalent mutants by similarity.** Waiver requires an exact compiler or SMT proof per `E044` (H5).
4. **Never add external LLM or cloud dependencies.** Offline hashing, diffusion, and SQ8 updates finish locally in `350 ms`.

---

## 11. References

1. N. Shervashidze, P. Schweitzer, E. J. van Leeuwen, K. Mehlhorn, and K. M. Borgwardt, "Weisfeiler-Lehman Graph Kernels," *JMLR*, vol. 12, pp. 2539–2561, 2011. DOI: [10.5555/1953048.2078187](https://dl.acm.org/doi/10.5555/1953048.2078187).
2. I. D. Baxter, A. Yahin, L. Moura, M. Sant'Anna, and L. Bier, "Clone Detection Using Abstract Syntax Trees," *ICSM*, pp. 368–377, 1998. DOI: [10.1109/ICSM.1998.738528](https://doi.org/10.1109/ICSM.1998.738528).
3. C. K. Roy and J. R. Cordy, "A Survey on Software Clone Detection Research," Queen's University Technical Report 2007-541, 2007.
4. L. Jiang, G. Misherghi, Z. Su, and S. Glondu, "DECKARD: Scalable and Accurate Tree-Based Detection of Code Clones," *ICSE*, pp. 96–105, 2007. DOI: [10.1109/ICSE.2007.30](https://doi.org/10.1109/ICSE.2007.30).
5. Yu. A. Malkov and D. A. Yashunin, "Efficient and Robust Approximate Nearest Neighbor Search Using HNSW Graphs," *IEEE TPAMI*, vol. 42, no. 4, pp. 824–836, 2020. DOI: [10.1109/TPAMI.2018.2889473](https://doi.org/10.1109/TPAMI.2018.2889473).
6. H. Jégou, M. Douze, and C. Schmid, "Product Quantization for Nearest Neighbor Search," *IEEE TPAMI*, vol. 33, no. 1, pp. 117–128, 2011. DOI: [10.1109/TPAMI.2010.57](https://doi.org/10.1109/TPAMI.2010.57).
7. Y. Jia and M. Harman, "An Analysis and Survey of the Development of Mutation Testing," *IEEE TSE*, vol. 37, no. 5, pp. 649–678, 2011. DOI: [10.1109/TSE.2010.62](https://doi.org/10.1109/TSE.2010.62).
8. M. Papadakis, M. Kintis, J. Zhang, Y. Jia, Y. Le Traon, and M. Harman, "Mutation Testing Advances: An Analysis and Survey," *Advances in Computers*, vol. 112, pp. 275–378, 2019. DOI: [10.1016/bs.adcom.2018.03.015](https://doi.org/10.1016/bs.adcom.2018.03.015).
9. L. de Moura and N. Bjørner, "Z3: An Efficient SMT Solver," *TACAS*, LNCS vol. 4963, pp. 337–340, 2008. DOI: [10.1007/978-3-540-78800-3_24](https://doi.org/10.1007/978-3-540-78800-3_24).
10. N. P. Lopes, J. Lee, C.-K. Hur, Z. Liu, and J. Regehr, "Alive2: Bounded Translation Validation for LLVM," *PLDI*, pp. 65–79, 2021. DOI: [10.1145/3453483.3454030](https://doi.org/10.1145/3453483.3454030).
11. M. Ohm, H. Plate, A. Sykosch, and M. Meier, "Backstabber's Knife Collection: Open Source Supply Chain Attacks," *DIMVA*, LNCS vol. 12223, pp. 23–43, 2020. DOI: [10.1007/978-3-030-52683-2_2](https://doi.org/10.1007/978-3-030-52683-2_2).
12. Y. Feng, H. You, Z. Zhang, R. Ji, and Y. Gao, "Hypergraph Neural Networks," *AAAI*, vol. 33, no. 01, pp. 3558–3565, 2019. DOI: [10.1609/aaai.v33i01.33013558](https://doi.org/10.1609/aaai.v33i01.33013558).
13. D. Zhou, J. Huang, and B. Schölkopf, "Learning with Hypergraphs: Clustering, Classification, and Embedding," *NeurIPS*, vol. 19, pp. 1601–1608, 2006. DOI: [10.7551/mitpress/7503.003.0205](https://doi.org/10.7551/mitpress/7503.003.0205).
14. M. Böhme, V.-T. Pham, M.-D. Nguyen, and A. Roychoudhury, "Directed Greybox Fuzzing," *ACM CCS*, pp. 2329–2344, 2017. DOI: [10.1145/3133956.3134020](https://doi.org/10.1145/3133956.3134020).
15. H. Bunke, "On a Relation Between Graph Edit Distance and Maximum Common Subgraph," *Pattern Recognition Letters*, vol. 18, no. 8, pp. 689–694, 1997. DOI: [10.1016/S0167-8655(97)00179-7](https://doi.org/10.1016/S0167-8655(97)00179-7).
16. S. Horwitz, T. Reps, and D. Binkley, "Interprocedural Slicing Using Dependence Graphs," *ACM TOPLAS*, vol. 12, no. 1, pp. 26–60, 1990. DOI: [10.1145/77606.77608](https://doi.org/10.1145/77606.77608).
17. J. Pearl, *Causality: Models, Reasoning, and Inference*, 2nd ed. Cambridge University Press, 2009. DOI: [10.1017/CBO9780511803161](https://doi.org/10.1017/CBO9780511803161).
18. M. Woerister, N. Matsakis, et al., "Rustc Incremental Compilation Query System," *Rust Compiler Development Guide*, 2018. URL: https://rustc-dev-guide.rust-lang.org/query.html
19. M. A. Hammer, Y. P. Khoo, M. Hicks, and J. S. Foster, "Adapton: Composable, Demand-Driven Incremental Computation," *PLDI*, pp. 156–166, 2014. DOI: [10.1145/2594291.2594324](https://doi.org/10.1145/2594291.2594324).
20. F. McSherry, D. G. Murray, R. Isaacs, and M. Isard, "Differential Dataflow," *CIDR*, 2013.
21. A. Mokhov, N. Mitchell, and S. Peyton Jones, "Build Systems à la Carte," *Proc. ACM Program. Lang.* (ICFP), vol. 2, art. 79, 2018. DOI: [10.1145/3236774](https://doi.org/10.1145/3236774).
22. G. C. Necula, "Proof-Carrying Code," *POPL*, pp. 106–119, 1997. DOI: [10.1145/263699.263712](https://doi.org/10.1145/263699.263712).
23. J.-B. Tristan and X. Leroy, "Formal Verification of Translation Validators," *POPL*, pp. 17–27, 2008. DOI: [10.1145/1328897.1328444](https://doi.org/10.1145/1328897.1328444).
24. M. Willsey, C. Nandi, Y. R. Wang, O. Flatt, Z. Tatlock, and P. Panchekha, "egg: Fast and Extensible Equality Saturation," *Proc. ACM Program. Lang.* (POPL), vol. 5, art. 23, 2021. DOI: [10.1145/3434304](https://doi.org/10.1145/3434304).
25. Y. Zhang, Y. R. Wang, O. Flatt, D. Cao, P. Zucker, E. Rosenthal, Z. Tatlock, and M. Willsey, "Better Together: Unifying Datalog and Equality Saturation (egglog)," *Proc. ACM Program. Lang.* (PLDI), vol. 7, art. 125, 2023. DOI: [10.1145/3591239](https://doi.org/10.1145/3591239).
26. A. Reinking, N. Xie, L. de Moura, and D. Leijen, "Perceus: Garbage Free Reference Counting with Reuse," *PLDI*, pp. 96–111, 2021. DOI: [10.1145/3453483.3454032](https://doi.org/10.1145/3453483.3454032).
27. J. Hoffmann and M. Hofmann, "Amortized Resource Analysis with Polynomial Potential," *ESOP*, LNCS vol. 6012, pp. 287–306, 2010. DOI: [10.1007/978-3-642-11957-6_16](https://doi.org/10.1007/978-3-642-11957-6_16).
28. F. Yamaguchi, N. Golde, D. Arp, and K. Rieck, "Modeling and Discovering Vulnerabilities with Code Property Graphs," *IEEE Symposium on Security and Privacy (S&P)*, pp. 590–604, 2014. DOI: [10.1109/SP.2014.44](https://doi.org/10.1109/SP.2014.44).
29. B. Scholz, H. Jordan, P. Subotić, and T. Westmann, "On Fast Large-Scale Program Analysis in Datalog," *Proc. 25th International Conference on Compiler Construction (CC)*, pp. 196–206, 2016. DOI: [10.1145/2892208.2892226](https://doi.org/10.1145/2892208.2892226).
30. H. Jordan, B. Scholz, and P. Subotić, "Soufflé: On Synthesis of Program Analyzers," *CAV*, LNCS vol. 9780, pp. 422–430, 2016. DOI: [10.1007/978-3-319-41540-6_23](https://doi.org/10.1007/978-3-319-41540-6_23).
31. U. Alon, M. Zilberstein, O. Levy, and E. Yahav, "code2vec: Learning Distributed Representations of Code," *Proc. ACM Program. Lang. (POPL)*, vol. 3, art. 40, 2019. DOI: [10.1145/3290353](https://doi.org/10.1145/3290353).
32. D. Guo, S. Ren, S. Lu, Z. Feng, D. Tang, S. Liu, L. Zhou, N. Duan, A. Svyatkovskiy, S. Fu, M. Tufano, S. K. Deng, C. Clement, D. Drain, N. Sundaresan, J. Yin, D. Jiang, and M. Zhou, "GraphCodeBERT: Pre-training Code Representations with Data Flow," *ICLR*, 2021. URL: https://arxiv.org/abs/2009.08366.
33. R. H. Untch, A. J. Offutt, and M. J. Harrold, "Mutation Analysis Using Mutant Schemata," *ISSTA*, pp. 139–148, 1993. DOI: [10.1145/154183.154265](https://doi.org/10.1145/154183.154265).
34. M. Tofte and J.-P. Talpin, "Implementation of the Typed Call-by-Value $\lambda$-Calculus Using a Stack of Regions," *POPL*, pp. 188–201, 1994. DOI: [10.1145/174675.177855](https://doi.org/10.1145/174675.177855).
35. J.-D. Choi, M. Gupta, M. Serrano, V. C. Sreedhar, and S. Midkiff, "Escape Analysis for Java," *OOPSLA*, pp. 1–19, 1999. DOI: [10.1145/320384.320386](https://doi.org/10.1145/320384.320386).
36. D. Lemire and L. Boytsov, "Decoding Billions of Integers per Second Through Vectorization," *Software: Practice and Experience*, vol. 45, no. 1, pp. 1–29, 2015. DOI: [10.1002/spe.2203](https://doi.org/10.1002/spe.2203).
37. S. Chambi, D. Lemire, O. Kaser, and R. Godin, "Better Bitmap Performance with Roaring Bitmaps," *Software: Practice and Experience*, vol. 46, no. 5, pp. 709–719, 2016. DOI: [10.1002/spe.2325](https://doi.org/10.1002/spe.2325).
38. D. Lemire, O. Kaser, N. Kurz, L. Deri, C. O'Hara, F. Saint-Jacques, and G. Ssi-Yan-Kai, "Roaring Bitmaps: Implementation of an Optimized Software Library," *Software: Practice and Experience*, vol. 48, no. 4, pp. 867–895, 2018. DOI: [10.1002/spe.2560](https://doi.org/10.1002/spe.2560).
39. D. Lemire, N. Kurz, and C. Rupp, "Stream VByte: Faster Byte-Oriented Integer Compression," *Information Processing Letters*, vol. 130, pp. 1–6, 2018. DOI: [10.1016/j.ipl.2017.09.011](https://doi.org/10.1016/j.ipl.2017.09.011).
40. D. Lemire, "Fast Random Integer Generation in an Interval," *ACM Transactions on Modeling and Computer Simulation (TOMACS)*, vol. 29, no. 1, art. 3, pp. 1–12, 2019. DOI: [10.1145/3230636](https://doi.org/10.1145/3230636).
41. G. Langdale and D. Lemire, "Parsing Gigabytes of JSON per Second," *The VLDB Journal*, vol. 28, no. 6, pp. 941–960, 2019. DOI: [10.1007/s00778-019-00578-5](https://doi.org/10.1007/s00778-019-00578-5).
42. D. Lemire, "Number Parsing at a Gigabyte per Second," *Software: Practice and Experience*, vol. 51, no. 8, pp. 1700–1727, 2021. DOI: [10.1002/spe.2984](https://doi.org/10.1002/spe.2984).
43. J. Keiser and D. Lemire, "Validating UTF-8 in Less Than One Instruction per Byte," *Software: Practice and Experience*, vol. 51, no. 5, pp. 950–964, 2021. DOI: [10.1002/spe.2920](https://doi.org/10.1002/spe.2920).
44. R. C. Holte, A. Felner, G. Sharon, N. R. Sturtevant, and J. Chen, "MM: A Bidirectional Search Algorithm That Is Guaranteed to Meet in the Middle," *Artificial Intelligence*, vol. 252, pp. 232–266, 2017. DOI: [10.1016/j.artint.2017.05.004](https://doi.org/10.1016/j.artint.2017.05.004).
45. M. E. J. Newman and M. Girvan, "Finding and Evaluating Community Structure in Networks," *Physical Review E*, vol. 69, no. 2, art. 026113, 2004. DOI: [10.1103/PhysRevE.69.026113](https://doi.org/10.1103/PhysRevE.69.026113).
46. V. A. Traag, L. Waltman, and N. J. van Eck, "From Louvain to Leiden: Guaranteeing Well-Connected Communities," *Scientific Reports*, vol. 9, art. 5233, 2019. DOI: [10.1038/s41598-019-41695-z](https://doi.org/10.1038/s41598-019-41695-z).
47. B. P. Welford, "Note on a Method for Calculating Corrected Sums of Squares and Products," *Technometrics*, vol. 4, no. 3, pp. 419–420, 1962. DOI: [10.1080/00401706.1962.10490022](https://doi.org/10.1080/00401706.1962.10490022).

---

## 12. Revision History

This log records every revision of `PAPER.md` from initial creation through the current release.

| Date | Version / Commit | Summary of Changes |
| :--- | :--- | :--- |
| `2026-12-28` | `1.0.0` (`8038d156`) | Created initial HyperVec technical report covering six hypotheses (`H1–H6`), five extended pillars (`P1–P5`), live inventory, and `8` Z3 proofs (`01–08`). |
| `2026-12-28` | `1.0.0` (`81287da1`) | Updated X-Algorithm feed-ranker baseline to lead with apples-to-apples single-thread speedup (`2.4x`, `508` vs `210 feeds/s`). |
| `2026-12-28` | `1.0.2` (`bf95b20f`) | Resolved adversarial audit findings: tightened unit-weight Laplacian clamp, labeled-edge metric, structural reachability wording, and four-tier evidence classification. |
| `2026-12-28` | `1.0.2` (`1bfcd6f3`) | Added §5 Proof-Carrying Incremental Computation (`PackedCsrGraph`, 5-state evidence lattice, SQ8 vector interning, PCO) and Z3 proofs `09–12`. |
| `2026-12-29` | `1.0.2` (`67e70e6f`) | Replaced early estimates with checked-in JSON receipts (`hypergraph_csr`, `hypervec_clones`, `scale_recall`, `x_algorithm` `3.1x` 1T / `654 feeds/s`). |
| `2026-12-29` | `1.0.2` (`265374b1`) | Added §7.5 covering GPU codegen, embedded MCU WCET proofs, 6-backend Turing-completeness parity, and FIPS 202–205 post-quantum cryptography. |
| `2026-12-30` | `1.0.2` (`98b4d112`) | Added §5.5 Unified Multi-Domain Program Analysis (`prpl graph analyze`), Theorem 13 (`13_unified_multi_domain_analysis_soundness.smt2`), and §7.6 live evaluation. |
| `2026-12-30` | `1.0.2` (`2b5021b7`) | Added §5.6 SQLite BLOB range seeks, keyset pagination, rolling migrations, `.prplg` snapshots, 64-shard federation, Proofs `14–15`, and §7.7 speedups. |
| `2026-12-31` | `1.0.3` (`9c98b6cb`) | Added §5.7–§5.11 covering bidirectional search, centered SQ8/GBDT, ReLU-Norm, hot/cold layout, Lemire kernels, and Schema v2. Added §7.8 and Proofs `16–25`. |
| `2026-12-31` | `1.0.3` (`db748523`) | Added §5.12 Pluggable Language-Agnostic Hypergraph Policy Engine, policy algebra, five evaluators, language governance table, and STRIDE threat-model closure. |
| `2026-12-31` | `1.0.3` (`0077f020`) | Expanded §5.12 with 18-view `hql` coverage, four-layer SQL injection hardening, empirical regression case studies, and related-work citations. |
| `2027-01-01` | `1.0.3` (`a2a78bc3`) | Separated `v1.0.0` baseline counts from `v1.0.3` receipt metrics in §7.1 and aligned repository-wide audit figures. |
| `2027-01-01` | `1.0.3` (`alpha.8.9`) | Added SQL aggregation formulas and `perf_receipt.json` provenance in §7.1. Added `11+1` policy-pack (`89` rules, `180/180` fixtures), X29 Annex H results, and §12 Revision History. |
| `2027-01-01` | `1.0.3` (`420dd51a`) | Reconstructed live §7.1 SQL metrics on `420dd51a` and synced `perf_receipt.json` (`5769a3c9`). Updated policy totals (`12+1` packs, `115` rules, `233/233` fixtures) and `verify_formal.sh` timing (`79.05 s`, Alethe `0.89 s`). |
| `2027-01-01` | `1.0.3` (`alpha.8.9`) | Added §7.9 for the 10-repo polyglot hypergraph audit (`22,064` files, `12.6x`–`5,498.8x` speedups, `10` issues). |
| `2027-01-01` | `1.0.3` (`alpha.8.9`) | Expanded §7.9 to the 13-repo campaign (`omarchy`, `blood`, `sglang`; `5.4x`–`56,991x` speedups). Documented `perf_leak_consistency` adapter, five SQL views, and policy pack. |
| `2027-01-01` | `1.0.3` (`alpha.8.9`) | Added 14th audit (`omacom/omarchy#26294` Bash `systemd-hibernate` hook, `34.0x`–`471.6x`) and upstream PR `#26288` validation (`768x` fewer reads). |
| `2027-01-01` | `1.0.3` (`alpha.8.9`) | Added §7.10 on assertion-linked RIPR mutation proving (`4` Z3 `5.5.0.0` theorems, `0.00%` error on `1,213` mutants). Added the Unified 7-Domain Hypergraph Model. |
