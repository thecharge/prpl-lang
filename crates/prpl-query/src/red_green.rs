//! Demand-driven red-green early-cutoff query database backed by the 3-table UUID hypergraph.

use crate::graph::HyperGraph;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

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
}
