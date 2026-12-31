//! Demand-driven red-green early-cutoff query database backed by the 3-table UUID hypergraph.
//!
//! Includes independent per-symbol semantic facets (`SymbolFacets`), callee facet dependency
//! tracking for caller invalidation, and Tarjan SCC cycle detection with bounded fixpoint
//! widening (Tasks 7.2–7.5, 7.8).

use crate::evidence::EvidenceLevel;
use crate::graph::HyperGraph;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Independent semantic facet kinds for a single symbol (Task 7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    not(target_arch = "wasm32"),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(not(target_arch = "wasm32"), serde(rename_all = "snake_case"))]
pub enum FacetKind {
    /// Lowered IR / inlined body digest.
    Ir,
    /// Public ABI / type signature digest.
    Abi,
    /// Effect summary digest (IO, mutations, capabilities).
    Effects,
    /// Security / trust-boundary summary digest.
    Security,
    /// Resource / allocation / loop-bound summary digest.
    Resource,
    /// Debug info / comments / source spans digest.
    Debug,
}

impl FacetKind {
    /// Canonical facet pass suffix string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ir => "ir_digest",
            Self::Abi => "abi_digest",
            Self::Effects => "effects_digest",
            Self::Security => "security_digest",
            Self::Resource => "resource_digest",
            Self::Debug => "debug_digest",
        }
    }
}

/// Six independent per-symbol semantic facets enabling fine-grained early cutoff (Task 7.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(
    not(target_arch = "wasm32"),
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct SymbolFacets {
    /// Lowered IR / body semantics digest.
    pub ir_digest: String,
    /// Public ABI / signature digest.
    pub abi_digest: String,
    /// Effect summary digest.
    pub effects_digest: String,
    /// Security / taint / unsafe summary digest.
    pub security_digest: String,
    /// Resource / loop / allocation summary digest.
    pub resource_digest: String,
    /// Debug / comments / formatting digest.
    pub debug_digest: String,
}

impl SymbolFacets {
    /// Read the digest for a specific [`FacetKind`].
    #[must_use]
    pub fn get(&self, kind: FacetKind) -> &str {
        match kind {
            FacetKind::Ir => &self.ir_digest,
            FacetKind::Abi => &self.abi_digest,
            FacetKind::Effects => &self.effects_digest,
            FacetKind::Security => &self.security_digest,
            FacetKind::Resource => &self.resource_digest,
            FacetKind::Debug => &self.debug_digest,
        }
    }

    /// Return the sorted list of facets whose digests differ between `self` and `other`.
    #[must_use]
    pub fn diff(&self, other: &Self) -> Vec<FacetKind> {
        const ALL: [FacetKind; 6] = [
            FacetKind::Ir,
            FacetKind::Abi,
            FacetKind::Effects,
            FacetKind::Security,
            FacetKind::Resource,
            FacetKind::Debug,
        ];
        ALL.into_iter()
            .filter(|&k| self.get(k) != other.get(k))
            .collect()
    }

    /// Extract deterministic semantic facets from a function's source snippet.
    #[must_use]
    pub fn from_source(src: &str) -> Self {
        let mut sig_lines = Vec::new();
        let mut body_lines = Vec::new();
        let mut effect_lines = Vec::new();
        let mut security_lines = Vec::new();
        let mut resource_lines = Vec::new();
        let mut brace_depth: usize = 0;
        let mut in_sig_header = false;

        for raw in src.lines() {
            let Some(code) = strip_comments_preserving_strings(raw) else {
                continue;
            };
            classify_source_line(
                &code,
                &mut brace_depth,
                &mut in_sig_header,
                &mut sig_lines,
                &mut body_lines,
            );
            if has_effect_token(&code) {
                effect_lines.push(code.clone());
            }
            if has_security_token(&code) {
                security_lines.push(code.clone());
            }
            if has_resource_token(&code) {
                resource_lines.push(code);
            }
        }

        Self {
            ir_digest: QueryDb::digest_bytes(body_lines.join("\n").as_bytes()),
            abi_digest: QueryDb::digest_bytes(sig_lines.join("\n").as_bytes()),
            effects_digest: QueryDb::digest_bytes(effect_lines.join("\n").as_bytes()),
            security_digest: QueryDb::digest_bytes(security_lines.join("\n").as_bytes()),
            resource_digest: QueryDb::digest_bytes(resource_lines.join("\n").as_bytes()),
            debug_digest: QueryDb::digest_bytes(src.as_bytes()),
        }
    }
}

fn classify_source_line(
    code: &str,
    brace_depth: &mut usize,
    in_sig_header: &mut bool,
    sig_lines: &mut Vec<String>,
    body_lines: &mut Vec<String>,
) {
    let at_top = *brace_depth == 0;
    if at_top && (*in_sig_header || is_fn_header(code)) {
        if let Some((before, after)) = split_first_open_brace(code) {
            if !before.is_empty() {
                sig_lines.push(before.to_string());
                if before.starts_with('@') {
                    body_lines.push(before.to_string());
                }
            }
            if !after.is_empty() {
                body_lines.push(after.to_string());
            }
            *in_sig_header = false;
        } else {
            sig_lines.push(code.to_string());
            if code.starts_with('@') {
                body_lines.push(code.to_string());
            }
            *in_sig_header = true;
        }
    } else {
        body_lines.push(code.to_string());
    }
    update_brace_depth(code, brace_depth);
}

fn consume_quoted_char(trimmed: &str, i: usize, quote: &mut Option<u8>, out: &mut String) -> usize {
    let bytes = trimmed.as_bytes();
    let b = bytes[i];
    if b == b'\\' && i + 1 < bytes.len() {
        let next = trimmed[i + 1..].chars().next().unwrap_or(' ');
        out.push('\\');
        out.push(next);
        return i + 1 + next.len_utf8();
    }
    let ch = trimmed[i..].chars().next().unwrap_or(' ');
    out.push(ch);
    if Some(b) == *quote {
        *quote = None;
    }
    i + ch.len_utf8()
}

fn strip_comments_preserving_strings(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with("/*")
    {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut out = String::with_capacity(trimmed.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        if quote.is_some() {
            i = consume_quoted_char(trimmed, i, &mut quote, &mut out);
            continue;
        }
        let b = bytes[i];
        if matches!(b, b'"' | b'\'' | b'`') {
            quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if trimmed[i..].starts_with("//") {
            break;
        }
        if trimmed[i..].starts_with("/*")
            && let Some(rel_end) = trimmed[i + 2..].find("*/")
        {
            out.push(' ');
            i += rel_end + 4;
            continue;
        }
        let ch = trimmed[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    let cleaned = out.trim();
    (!cleaned.is_empty()).then(|| cleaned.to_string())
}

fn is_fn_header(code: &str) -> bool {
    let prefix = code.split('{').next().unwrap_or(code);
    let Some(pos) = prefix.find("fn ").or_else(|| prefix.find("def ")) else {
        return false;
    };
    !prefix[..pos].contains('=')
}

fn split_first_open_brace(code: &str) -> Option<(&str, &str)> {
    let bytes = code.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' || b == b'`' {
            quote = Some(b);
        } else if b == b'{' {
            return Some((code[..i].trim(), code[i + 1..].trim()));
        }
        i += 1;
    }
    None
}

fn update_brace_depth(code: &str, depth: &mut usize) {
    let bytes = code.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' || b == b'`' {
            quote = Some(b);
        } else if b == b'{' {
            *depth += 1;
        } else if b == b'}' {
            *depth = depth.saturating_sub(1);
        }
        i += 1;
    }
}

fn has_effect_token(code: &str) -> bool {
    ["io.", "fs.", "net.", "env::", "println", "print(", "write("]
        .iter()
        .any(|tok| code.contains(tok))
}

fn has_security_token(code: &str) -> bool {
    [
        "unsafe",
        "extern ",
        "malloc(",
        "memcpy(",
        "aws_access_key",
        "secret",
    ]
    .iter()
    .any(|tok| code.contains(tok))
}

fn has_resource_token(code: &str) -> bool {
    [
        "for ",
        "while ",
        "loop ",
        "mem.limit",
        "Vec::with_capacity",
        "alloc",
    ]
    .iter()
    .any(|tok| code.contains(tok))
}

/// Result of bounded fixpoint evaluation over a cyclic query SCC (Task 7.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CycleFixpointOutcome {
    /// Fixpoint stabilized in `iterations` steps.
    Converged {
        /// Converged payload bytes.
        payload: Vec<u8>,
        /// Number of iterations required to reach fixpoint.
        iterations: usize,
    },
    /// Failed to converge within `max_iters`; widened fail-closed to `EvidenceLevel::Unknown`.
    NonConvergent {
        /// Iteration budget exhausted before convergence.
        iterations: usize,
    },
}

/// Detect strongly connected components (Tarjan's algorithm) over directed query dependencies.
///
/// Returns every SCC containing a cycle (either size > 1 or an explicit self-loop).
#[must_use]
pub fn detect_cyclic_sccs(edges: &[(String, String)]) -> Vec<Vec<String>> {
    let mut adj: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut nodes: BTreeSet<&str> = BTreeSet::new();
    for (u, v) in edges {
        nodes.insert(u.as_str());
        nodes.insert(v.as_str());
        adj.entry(u.as_str()).or_default().insert(v.as_str());
    }
    let mut state = TarjanState::default();
    for &node in &nodes {
        if !state.index.contains_key(node) {
            tarjan_dfs(node, &adj, &mut state);
        }
    }
    state
        .sccs
        .into_iter()
        .filter(|scc| {
            scc.len() > 1
                || (scc.len() == 1
                    && adj
                        .get(scc[0].as_str())
                        .is_some_and(|s| s.contains(scc[0].as_str())))
        })
        .collect()
}

#[derive(Default)]
struct TarjanState<'a> {
    next_idx: usize,
    index: BTreeMap<&'a str, usize>,
    lowlink: BTreeMap<&'a str, usize>,
    on_stack: BTreeSet<&'a str>,
    stack: Vec<&'a str>,
    sccs: Vec<Vec<String>>,
}

fn tarjan_dfs<'a>(
    v: &'a str,
    adj: &BTreeMap<&'a str, BTreeSet<&'a str>>,
    st: &mut TarjanState<'a>,
) {
    let idx = st.next_idx;
    st.next_idx += 1;
    st.index.insert(v, idx);
    st.lowlink.insert(v, idx);
    st.stack.push(v);
    st.on_stack.insert(v);

    if let Some(neighbors) = adj.get(v) {
        for &w in neighbors {
            if !st.index.contains_key(w) {
                tarjan_dfs(w, adj, st);
                let low = st.lowlink[v].min(st.lowlink[w]);
                st.lowlink.insert(v, low);
            } else if st.on_stack.contains(w) {
                let low = st.lowlink[v].min(st.index[w]);
                st.lowlink.insert(v, low);
            }
        }
    }

    if st.lowlink[v] == st.index[v] {
        let mut comp = Vec::new();
        while let Some(w) = st.stack.pop() {
            st.on_stack.remove(w);
            comp.push(w.to_string());
            if w == v {
                break;
            }
        }
        comp.sort();
        st.sccs.push(comp);
    }
}

/// Outcome of a red-green query evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryStatus {
    /// Cached value reused without recomputation.
    GreenHit,
    /// Recomputed, but output digest matched prior cached output (early cutoff).
    GreenCutoff,
    /// Recomputed and output digest changed (downstream dependents must re-verify).
    RedChanged,
}

#[derive(Debug, Clone)]
struct Memo {
    input_digest: String,
    output_digest: String,
    payload: Vec<u8>,
}

/// Pure-Rust red-green incremental query store that records every pass in `HyperGraph`.
#[derive(Debug, Default)]
pub struct QueryDb {
    compiler_digest: String,
    graph: HyperGraph,
    memos: BTreeMap<String, Memo>,
}

impl QueryDb {
    /// Create a query database bound to `compiler_digest` (e.g. `sha256(current_exe())`).
    #[must_use]
    pub fn new(compiler_digest: impl Into<String>) -> Self {
        Self {
            compiler_digest: compiler_digest.into(),
            graph: HyperGraph::new(),
            memos: BTreeMap::new(),
        }
    }

    /// Access the underlying 3-table UUID hypergraph.
    #[must_use]
    pub fn graph(&self) -> &HyperGraph {
        &self.graph
    }

    /// Mutable access to the underlying 3-table UUID hypergraph.
    pub fn graph_mut(&mut self) -> &mut HyperGraph {
        &mut self.graph
    }

    /// Compute SHA-256 hex digest of arbitrary bytes.
    #[must_use]
    pub fn digest_bytes(bytes: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(bytes);
        format!("{:x}", h.finalize())
    }

    /// Hydrate prior output digests from the embedded `SQLite` hypergraph for early-cutoff reuse.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn hydrate_from_sqlite(
        &mut self,
        store: &crate::sqlite_store::SqliteHyperGraph,
    ) -> std::io::Result<usize> {
        let loaded = store
            .hydrate_query_memos(&self.compiler_digest)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let count = loaded.len();
        for (key, (input_digest, output_digest)) in loaded {
            self.memos.entry(key).or_insert(Memo {
                input_digest,
                output_digest,
                payload: Vec::new(),
            });
        }
        Ok(count)
    }

    /// Persist all recorded pass hyperedges from this query session into `SQLite`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn persist_to_sqlite(
        &self,
        store: &mut crate::sqlite_store::SqliteHyperGraph,
    ) -> std::io::Result<()> {
        store.flush_graph(&self.graph)
    }

    /// Evaluate `(pass, subject)` with red-green early cutoff and record `(1, elapsed_ns)`.
    pub fn eval<F>(
        &mut self,
        pass: &str,
        subject: &str,
        input_digest: &str,
        elapsed_ns: u64,
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        let scoped_input = Self::digest_bytes(
            format!(
                "{}:{}:{}:{}",
                self.compiler_digest, pass, subject, input_digest
            )
            .as_bytes(),
        );
        let memo_key = format!("{pass}:{subject}");
        if let Some(prev) = self.memos.get(&memo_key)
            && prev.input_digest == scoped_input
        {
            let payload = prev.payload.clone();
            let out_digest = prev.output_digest.clone();
            self.record_pass(
                pass,
                subject,
                &scoped_input,
                &out_digest,
                QueryStatus::GreenHit,
                0,
            );
            return (payload, QueryStatus::GreenHit);
        }
        let payload = compute();
        let out_digest = Self::digest_bytes(&payload);
        let status = match self.memos.get(&memo_key) {
            Some(prev) if prev.output_digest == out_digest => QueryStatus::GreenCutoff,
            _ => QueryStatus::RedChanged,
        };
        self.memos.insert(
            memo_key,
            Memo {
                input_digest: scoped_input.clone(),
                output_digest: out_digest.clone(),
                payload: payload.clone(),
            },
        );
        self.record_pass(
            pass,
            subject,
            &scoped_input,
            &out_digest,
            status,
            elapsed_ns,
        );
        (payload, status)
    }

    fn record_pass(
        &mut self,
        pass: &str,
        subject: &str,
        scoped_input: &str,
        output_digest: &str,
        status: QueryStatus,
        elapsed_ns: u64,
    ) {
        let pass_k = format!("pass:{pass}");
        let subj_k = format!("subject:{subject}");
        let out_k = format!("out:{output_digest}");
        let comp_k = format!("compiler:{}", self.compiler_digest);
        let in_k = format!("in:{scoped_input}");
        let stat_k = match status {
            QueryStatus::GreenHit => "status:hit",
            QueryStatus::GreenCutoff => "status:cutoff",
            QueryStatus::RedChanged => "status:miss",
        };
        self.graph.add_edge(
            &[&pass_k, &subj_k, &comp_k, &out_k, stat_k, &in_k],
            1,
            elapsed_ns,
        );
    }

    /// Evaluate all 6 semantic facets of `symbol` with independent per-facet early cutoff (Task 7.2).
    ///
    /// Returns the list of facets whose digests changed (`QueryStatus::RedChanged`).
    pub fn eval_symbol_facets(
        &mut self,
        symbol: &str,
        source_digest: &str,
        facets: &SymbolFacets,
    ) -> Vec<FacetKind> {
        const ALL: [FacetKind; 6] = [
            FacetKind::Ir,
            FacetKind::Abi,
            FacetKind::Effects,
            FacetKind::Security,
            FacetKind::Resource,
            FacetKind::Debug,
        ];
        let mut changed = Vec::new();
        for kind in ALL {
            let pass = format!("facet:{}", kind.as_str());
            let val = facets.get(kind).as_bytes().to_vec();
            let (_, status) = self.eval(&pass, symbol, source_digest, 0, || val);
            if status == QueryStatus::RedChanged {
                changed.push(kind);
            }
        }
        changed
    }

    /// Return the current cached digest for `(symbol, facet)` if previously evaluated.
    #[must_use]
    pub fn current_facet_digest(&self, symbol: &str, kind: FacetKind) -> Option<String> {
        let key = format!("facet:{}:{symbol}", kind.as_str());
        self.memos
            .get(&key)
            .map(|m| String::from_utf8_lossy(&m.payload).into_owned())
    }

    /// Evaluate a caller query that explicitly depends on specific callee facets (Task 7.3).
    ///
    /// If a callee's `ir_digest` (for inlined calls), `effects_digest`, or `resource_digest`
    /// changes while `abi_digest` is unchanged, the caller's input digest still changes and
    /// forces recomputation.
    pub fn eval_caller_with_deps<F>(
        &mut self,
        pass: &str,
        caller: &str,
        caller_input: &str,
        callee_deps: &[(&str, &[FacetKind])],
        elapsed_ns: u64,
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        let mut dep_buf = String::from(caller_input);
        for &(callee, facets) in callee_deps {
            for &kind in facets {
                let d = self
                    .current_facet_digest(callee, kind)
                    .unwrap_or_else(|| "missing".to_string());
                dep_buf.push('|');
                dep_buf.push_str(callee);
                dep_buf.push(':');
                dep_buf.push_str(kind.as_str());
                dep_buf.push('=');
                dep_buf.push_str(&d);
            }
        }
        let combined_input = Self::digest_bytes(dep_buf.as_bytes());
        self.eval(pass, caller, &combined_input, elapsed_ns, compute)
    }

    /// Evaluate a cyclic SCC with bounded fixpoint iteration and sound widening (Task 7.4).
    ///
    /// Returns `EvidenceLevel::Bounded` when the iteration stabilizes within `max_iters`,
    /// or `EvidenceLevel::Unknown` (fail-closed) when it does not converge.
    pub fn eval_cyclic_scc<F>(
        &mut self,
        scc_id: &str,
        initial: Vec<u8>,
        max_iters: usize,
        mut step: F,
    ) -> (CycleFixpointOutcome, EvidenceLevel)
    where
        F: FnMut(&[u8], usize) -> Vec<u8>,
    {
        let budget = max_iters.max(1);
        let mut cur = initial;
        let mut cur_digest = Self::digest_bytes(&cur);

        for iter in 1..=budget {
            let next = step(&cur, iter);
            let next_digest = Self::digest_bytes(&next);
            if next_digest == cur_digest {
                let _ = self.eval("scc_fixpoint", scc_id, &next_digest, 0, || next.clone());
                return (
                    CycleFixpointOutcome::Converged {
                        payload: next,
                        iterations: iter,
                    },
                    EvidenceLevel::Bounded,
                );
            }
            cur = next;
            cur_digest = next_digest;
        }
        let _ = self.eval("scc_fixpoint", scc_id, "non_convergent", 0, || {
            b"unknown".to_vec()
        });
        (
            CycleFixpointOutcome::NonConvergent { iterations: budget },
            EvidenceLevel::Unknown,
        )
    }
}

/// Per-symbol 6-facet semantic diff report emitted by `prpl graph diff-facets` (`Task 6.10`).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct FacetDiffReport {
    /// Requested symbol key (e.g. `fn:crates/foo/src/lib.rs::bar` or file path).
    pub symbol: String,
    /// Whether a previous stored facet baseline was found.
    pub has_baseline: bool,
    /// Current 6 semantic facets computed for `symbol`.
    pub current: SymbolFacets,
    /// Changed facets relative to the stored baseline (all 6 if no baseline).
    pub changed_facets: Vec<FacetKind>,
}

/// Inspect the 6 semantic facets of `symbol` and report which facets changed (`Task 6.10`).
#[cfg(not(target_arch = "wasm32"))]
pub fn diff_symbol_facets(
    store: &crate::sqlite_store::SqliteHyperGraph,
    root: &std::path::Path,
    symbol: &str,
) -> std::io::Result<FacetDiffReport> {
    use rusqlite::{OptionalExtension, params};
    let rel_file = symbol
        .strip_prefix("fn:")
        .and_then(|s| s.split("::").next())
        .or_else(|| symbol.strip_prefix("file:"))
        .unwrap_or(symbol);
    let src = std::fs::read_to_string(root.join(rel_file))?;
    let current = SymbolFacets::from_source(&src);
    let key = format!("facet_baseline:{symbol}");
    let prev_raw: Option<String> = store
        .conn()
        .query_row(
            "SELECT edges_json FROM graph_snapshots WHERE snap_id = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .map_err(std::io::Error::other)?;
    let (has_baseline, changed_facets) = match prev_raw {
        Some(json) => {
            let baseline: SymbolFacets =
                serde_json::from_str(&json).map_err(std::io::Error::other)?;
            (true, baseline.diff(&current))
        }
        None => (
            false,
            vec![
                FacetKind::Ir,
                FacetKind::Abi,
                FacetKind::Effects,
                FacetKind::Security,
                FacetKind::Resource,
                FacetKind::Debug,
            ],
        ),
    };
    let json = serde_json::to_string(&current).map_err(std::io::Error::other)?;
    let now = prpl_stdlib::iso::uuid_v7();
    store
        .conn()
        .execute(
            "INSERT OR REPLACE INTO graph_snapshots(\
                snap_id, created_at, edges_json, vectors_json, \
                git_commit, compiler_digest, schema_version, index_digest, merkle_root\
             ) VALUES(?1, ?2, ?3, '{}', '', '', 1, '', '')",
            params![key, now, json],
        )
        .map_err(std::io::Error::other)?;
    Ok(FacetDiffReport {
        symbol: symbol.to_string(),
        has_baseline,
        current,
        changed_facets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_facets_isolate_comment_and_body_edits() {
        let base = "fn sum(n: int) -> int {\n    let mut s = 0;\n    for i in 0..n { s += i; }\n    s\n}\n";
        let comment_edit = "// updated comment\nfn sum(n: int) -> int {\n    let mut s = 0;\n    for i in 0..n { s += i; }\n    s\n}\n";
        let body_edit = "fn sum(n: int) -> int {\n    let mut s = 1;\n    for i in 0..n { for j in 0..n { s += i + j; } }\n    s\n}\n";

        let f_base = SymbolFacets::from_source(base);
        let f_comment = SymbolFacets::from_source(comment_edit);
        let f_body = SymbolFacets::from_source(body_edit);

        assert_eq!(f_base.diff(&f_comment), vec![FacetKind::Debug]);
        let body_diff = f_base.diff(&f_body);
        assert!(body_diff.contains(&FacetKind::Ir));
        assert!(body_diff.contains(&FacetKind::Resource));
        assert!(!body_diff.contains(&FacetKind::Abi));
    }

    #[test]
    fn caller_invalidates_on_inlined_ir_and_effect_change_even_when_abi_unchanged() {
        let mut db = QueryDb::new("comp-1");
        let callee_v1 = SymbolFacets::from_source("fn helper(x: int) -> int {\n    x + 1\n}\n");
        let _ = db.eval_symbol_facets("fn:helper", "src_v1", &callee_v1);

        let (out1, st1) = db.eval_caller_with_deps(
            "compile",
            "fn:caller",
            "caller_src",
            &[(
                "fn:helper",
                &[
                    FacetKind::Abi,
                    FacetKind::Ir,
                    FacetKind::Effects,
                    FacetKind::Resource,
                ],
            )],
            10,
            || b"artifact_v1".to_vec(),
        );
        assert_eq!(st1, QueryStatus::RedChanged);
        assert_eq!(out1, b"artifact_v1");

        // Callee adds an IO effect and changes body while ABI signature stays identical.
        let callee_v2 = SymbolFacets::from_source(
            "fn helper(x: int) -> int {\n    io.println(x);\n    x + 2\n}\n",
        );
        assert_eq!(callee_v1.abi_digest, callee_v2.abi_digest);
        let changed = db.eval_symbol_facets("fn:helper", "src_v2", &callee_v2);
        assert!(changed.contains(&FacetKind::Ir));
        assert!(changed.contains(&FacetKind::Effects));
        assert!(!changed.contains(&FacetKind::Abi));

        let (out2, st2) = db.eval_caller_with_deps(
            "compile",
            "fn:caller",
            "caller_src",
            &[(
                "fn:helper",
                &[
                    FacetKind::Abi,
                    FacetKind::Ir,
                    FacetKind::Effects,
                    FacetKind::Resource,
                ],
            )],
            10,
            || b"artifact_v2".to_vec(),
        );
        assert_eq!(st2, QueryStatus::RedChanged);
        assert_eq!(out2, b"artifact_v2");
    }

    #[test]
    fn scc_detection_and_bounded_fixpoint_converge_or_fail_closed_unknown() {
        let edges = vec![
            ("a".to_string(), "b".to_string()),
            ("b".to_string(), "a".to_string()),
            ("b".to_string(), "c".to_string()),
            ("d".to_string(), "d".to_string()),
        ];
        let sccs = detect_cyclic_sccs(&edges);
        assert_eq!(sccs.len(), 2);
        assert!(sccs.contains(&vec!["a".to_string(), "b".to_string()]));
        assert!(sccs.contains(&vec!["d".to_string()]));

        let mut db = QueryDb::new("comp-1");
        let (conv, lvl_conv) = db.eval_cyclic_scc("scc_ab", vec![0], 10, |cur, _| {
            let v = cur[0].min(3);
            vec![(v + 1).min(3)]
        });
        assert_eq!(lvl_conv, EvidenceLevel::Bounded);
        assert!(matches!(
            conv,
            CycleFixpointOutcome::Converged { payload, .. } if payload == vec![3]
        ));

        let (non_conv, lvl_unk) = db.eval_cyclic_scc("scc_diverge", vec![0], 5, |cur, _| {
            vec![cur[0].wrapping_add(1)]
        });
        assert_eq!(lvl_unk, EvidenceLevel::Unknown);
        assert!(!lvl_unk.satisfies(EvidenceLevel::Tested));
        assert_eq!(
            non_conv,
            CycleFixpointOutcome::NonConvergent { iterations: 5 }
        );
    }

    struct EditScenario {
        name: &'static str,
        callee_src: &'static str,
        verifier: &'static str,
        env: &'static str,
        expect_caller_recompute: bool,
    }

    fn six_edit_scenarios() -> [EditScenario; 6] {
        [
            EditScenario {
                name: "comment_edit",
                callee_src: "// note\nfn f(x: int) -> int {\n    x + 1\n}\n",
                verifier: "v1",
                env: "e1",
                expect_caller_recompute: false,
            },
            EditScenario {
                name: "local_body_edit",
                callee_src: "fn f(x: int) -> int {\n    x + 2\n}\n",
                verifier: "v1",
                env: "e1",
                expect_caller_recompute: false,
            },
            EditScenario {
                name: "public_abi_edit",
                callee_src: "fn f(x: i64) -> i64 {\n    x + 2\n}\n",
                verifier: "v1",
                env: "e1",
                expect_caller_recompute: true,
            },
            EditScenario {
                name: "effect_resource_edit",
                callee_src: "fn f(x: i64) -> i64 {\n    io.println(x);\n    for i in 0..x {}\n    x + 2\n}\n",
                verifier: "v1",
                env: "e1",
                expect_caller_recompute: true,
            },
            EditScenario {
                name: "verifier_edit",
                callee_src: "fn f(x: i64) -> i64 {\n    io.println(x);\n    for i in 0..x {}\n    x + 2\n}\n",
                verifier: "v2",
                env: "e1",
                expect_caller_recompute: true,
            },
            EditScenario {
                name: "env_edit",
                callee_src: "fn f(x: i64) -> i64 {\n    io.println(x);\n    for i in 0..x {}\n    x + 2\n}\n",
                verifier: "v2",
                env: "e2",
                expect_caller_recompute: true,
            },
        ]
    }

    #[test]
    fn six_edit_cold_vs_incremental_equivalence() {
        let run_step = |db: &mut QueryDb, src: &str, verifier: &str, env: &str| {
            let facets = SymbolFacets::from_source(src);
            let _ = db.eval_symbol_facets("fn:f", &QueryDb::digest_bytes(src.as_bytes()), &facets);
            let caller_in = format!("caller|{verifier}|{env}");
            let deps: &[(&str, &[FacetKind])] = &[(
                "fn:f",
                &[FacetKind::Abi, FacetKind::Effects, FacetKind::Resource],
            )];
            let abi = facets.abi_digest.clone();
            let eff = facets.effects_digest.clone();
            let res = facets.resource_digest.clone();
            db.eval_caller_with_deps("artifact", "fn:main", &caller_in, deps, 1, move || {
                format!("{abi}|{eff}|{res}|{verifier}|{env}").into_bytes()
            })
        };

        let mut inc_db = QueryDb::new("comp-6edit");
        let _ = run_step(
            &mut inc_db,
            "fn f(x: int) -> int {\n    x + 1\n}\n",
            "v1",
            "e1",
        );

        let (mut executed, mut reused) = (0usize, 0usize);
        for sc in &six_edit_scenarios() {
            let (inc_bytes, status) = run_step(&mut inc_db, sc.callee_src, sc.verifier, sc.env);
            let mut cold_db = QueryDb::new("comp-6edit");
            let (cold_bytes, _) = run_step(&mut cold_db, sc.callee_src, sc.verifier, sc.env);
            assert_eq!(inc_bytes, cold_bytes, "mismatch on scenario {}", sc.name);
            if sc.expect_caller_recompute {
                assert_eq!(status, QueryStatus::RedChanged, "scenario {}", sc.name);
                executed += 1;
            } else {
                assert_eq!(status, QueryStatus::GreenHit, "scenario {}", sc.name);
                reused += 1;
            }
        }
        assert_eq!((executed, reused), (4, 2));
    }
}
