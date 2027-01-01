//! Security boundary dominance indexer and validator-deleted BFS gate (`Task 3.4`, Gate #2).
//!
//! Emits `idx:sec_entry`, `idx:call`, `idx:sec_validator`, and `idx:sec_sink` driven by
//! `security/validators.toml`, runs validator-deleted BFS over [`PackedCsrGraph`], and
//! enforces POSIX `SOCK_CLOEXEC` / `MSG_NOSIGNAL` hardening on socket/send call sites.

use super::{GateViolation, err_io};
use crate::graph::HyperGraph;
use crate::packed_csr::{PackedCsrGraph, edge_kind};
use crate::sqlite_store::{QueryFactory, SqliteHyperGraph};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::path::Path;

pub use prpl_constants::graph::{
    EDGE_IDX_CALL, EDGE_IDX_SEC_ENTRY, EDGE_IDX_SEC_SINK, EDGE_IDX_SEC_VALIDATOR,
    VALIDATORS_TOML_REL,
};

/// Typed security boundary policy loaded from `security/validators.toml`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct SecurityBoundaryPolicy {
    pub(super) boundary: BoundaryRules,
    pub(super) socket_policy: SocketPolicy,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub(super) struct BoundaryRules {
    pub(super) entry_prefixes: Vec<String>,
    pub(super) entry_names: Vec<String>,
    pub(super) validator_prefixes: Vec<String>,
    pub(super) sink_names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub(super) struct SocketPolicy {
    pub(super) enforce_cloexec: bool,
    pub(super) enforce_nosignal: bool,
    pub(super) socket_fns: Vec<String>,
    pub(super) cloexec_tokens: Vec<String>,
    pub(super) send_fns: Vec<String>,
    pub(super) nosignal_tokens: Vec<String>,
    pub(super) exempt_paths: Vec<String>,
}

fn sv(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

impl Default for BoundaryRules {
    fn default() -> Self {
        Self {
            entry_prefixes: sv(&[
                "http_handle_",
                "prpl_stage_handle_",
                "api_entry_",
                "sec_entry_",
            ]),
            entry_names: sv(&[
                "handle_http_request",
                "handle_stage_request",
                "dispatch_untrusted_request",
            ]),
            validator_prefixes: sv(&[
                "validate_",
                "verify_",
                "sanitize_",
                "check_auth",
                "check_capability",
                "enforce_sandbox",
                "prpl_validate_",
                "prpl_verify_",
            ]),
            sink_names: sv(&[
                "exec_untrusted",
                "raw_sql_exec",
                "open_unconfined",
                "eval_untrusted",
                "system",
                "popen",
                "dlopen",
            ]),
        }
    }
}

impl Default for SocketPolicy {
    fn default() -> Self {
        Self {
            enforce_cloexec: true,
            enforce_nosignal: true,
            socket_fns: sv(&["socket", "accept", "accept4"]),
            cloexec_tokens: sv(&["SOCK_CLOEXEC", "FD_CLOEXEC", "O_CLOEXEC"]),
            send_fns: sv(&["send", "sendto", "sendmsg"]),
            nosignal_tokens: sv(&["MSG_NOSIGNAL", "SO_NOSIGPIPE"]),
            exempt_paths: Vec::new(),
        }
    }
}

impl SecurityBoundaryPolicy {
    pub(super) fn load(root: &Path) -> Self {
        std::fs::read_to_string(root.join(VALIDATORS_TOML_REL))
            .ok()
            .and_then(|raw| toml::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    fn is_entry(&self, name: &str) -> bool {
        self.boundary.entry_names.iter().any(|n| n == name)
            || self
                .boundary
                .entry_prefixes
                .iter()
                .any(|p| name.starts_with(p.as_str()))
    }

    fn is_validator(&self, name: &str) -> bool {
        self.boundary
            .validator_prefixes
            .iter()
            .any(|p| name.starts_with(p.as_str()))
    }

    fn is_sink(&self, name: &str) -> bool {
        self.boundary.sink_names.iter().any(|s| s == name)
    }

    fn is_socket_exempt(&self, rel: &str) -> bool {
        self.socket_policy
            .exempt_paths
            .iter()
            .any(|p| p == rel || rel.ends_with(p.as_str()))
    }
}

/// Index a Rust or C11 production file for security boundaries, call graph, and socket flags.
pub(super) fn index_file(
    graph: &mut HyperGraph,
    policy: &SecurityBoundaryPolicy,
    rel: &str,
    file_key: &str,
    bytes: &[u8],
) {
    if is_ignored_path(rel) {
        return;
    }
    let ext = Path::new(rel).extension().and_then(|e| e.to_str());
    if !matches!(ext, Some("rs" | "c" | "h")) {
        return;
    }
    let src = String::from_utf8_lossy(bytes);
    let prod = if ext == Some("rs") {
        strip_cfg_test(&src)
    } else {
        &src
    };
    index_functions_and_calls(graph, policy, file_key, prod, ext == Some("rs"));
    if matches!(ext, Some("c" | "h")) && !policy.is_socket_exempt(rel) {
        index_socket_hardening(graph, policy, file_key, prod);
    }
}

fn is_ignored_path(rel: &str) -> bool {
    rel.starts_with("tests/")
        || rel.contains("/tests/")
        || rel.contains("/test_")
        || rel.ends_with("_test.rs")
        || rel.ends_with("_tests.rs")
        || rel.starts_with("examples/")
        || rel.starts_with("benchmarks/")
        || rel.starts_with("scripts/")
        || rel.starts_with("tooling/")
        || rel.contains("repo_index/")
}

fn strip_cfg_test(src: &str) -> &str {
    let mut off = 0;
    for line in src.split_inclusive('\n') {
        if line.trim() == "#[cfg(test)]" {
            return &src[..off];
        }
        off += line.len();
    }
    src
}

fn index_functions_and_calls(
    graph: &mut HyperGraph,
    policy: &SecurityBoundaryPolicy,
    file_key: &str,
    src: &str,
    is_rust: bool,
) {
    let (mut current_fn, mut brace_depth, mut last_validator) = (None::<String>, 0usize, None);
    for raw in src.lines() {
        let line = raw.split("//").next().unwrap_or(raw).trim();
        if line.is_empty() {
            continue;
        }
        if brace_depth == 0
            && let Some(fn_name) = extract_fn_decl(line, is_rust)
        {
            let sym = format!("sym:{fn_name}");
            if policy.is_entry(&fn_name) {
                graph.add_edge(&[EDGE_IDX_SEC_ENTRY, file_key, &sym], 1, 0);
            }
            if policy.is_validator(&fn_name) {
                graph.add_edge(&[EDGE_IDX_SEC_VALIDATOR, file_key, &sym], 1, 0);
            }
            if policy.is_sink(&fn_name) {
                graph.add_edge(&[EDGE_IDX_SEC_SINK, file_key, &sym], 1, 0);
            }
            current_fn = Some(sym);
            last_validator = None;
        }
        if let Some(ref caller) = current_fn {
            record_line_calls(graph, policy, file_key, caller, line, &mut last_validator);
        }
        brace_depth = update_brace_depth(brace_depth, line);
        if brace_depth == 0 && line.contains('}') {
            current_fn = None;
            last_validator = None;
        }
    }
}

fn record_line_calls(
    graph: &mut HyperGraph,
    policy: &SecurityBoundaryPolicy,
    file_key: &str,
    caller: &str,
    line: &str,
    last_validator: &mut Option<String>,
) {
    for callee in extract_call_names(line) {
        let callee_sym = format!("sym:{callee}");
        if callee_sym == caller {
            continue;
        }
        if policy.is_validator(&callee) {
            graph.add_edge(&[EDGE_IDX_SEC_VALIDATOR, file_key, &callee_sym], 1, 0);
            graph.add_edge(&[EDGE_IDX_CALL, caller, &callee_sym], 1, 0);
            *last_validator = Some(callee_sym);
        } else if policy.is_sink(&callee) {
            graph.add_edge(&[EDGE_IDX_SEC_SINK, file_key, &callee_sym], 1, 0);
            let src_node = last_validator.as_deref().unwrap_or(caller);
            graph.add_edge(&[EDGE_IDX_CALL, src_node, &callee_sym], 1, 0);
        } else if !is_control_keyword(&callee) {
            graph.add_edge(&[EDGE_IDX_CALL, caller, &callee_sym], 1, 0);
        }
    }
}

fn index_socket_hardening(
    graph: &mut HyperGraph,
    policy: &SecurityBoundaryPolicy,
    file_key: &str,
    src: &str,
) {
    let lines: Vec<&str> = src.lines().collect();
    for (idx, raw) in lines.iter().enumerate() {
        let line = raw.split("//").next().unwrap_or(raw).trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let calls = extract_call_names(line);
        let ctx = lines[idx.saturating_sub(24)..(idx + 12).min(lines.len())].join("\n");
        let sp = &policy.socket_policy;
        if sp.enforce_cloexec
            && calls.iter().any(|c| sp.socket_fns.iter().any(|s| s == c))
            && !sp.cloexec_tokens.iter().any(|t| ctx.contains(t.as_str()))
        {
            let tag = format!("socket_hazard:missing_sock_cloexec:line:{}", idx + 1);
            graph.add_edge(&[EDGE_IDX_SEC_SINK, file_key, &tag], 1, 0);
        }
        if sp.enforce_nosignal
            && calls.iter().any(|c| sp.send_fns.iter().any(|s| s == c))
            && !sp.nosignal_tokens.iter().any(|t| ctx.contains(t.as_str()))
        {
            let tag = format!("socket_hazard:missing_msg_nosignal:line:{}", idx + 1);
            graph.add_edge(&[EDGE_IDX_SEC_SINK, file_key, &tag], 1, 0);
        }
    }
}

/// Gate #2: fail closed on validator-bypassed entry->sink paths (`PackedCsrGraph` BFS) and
/// missing `SOCK_CLOEXEC` / `MSG_NOSIGNAL` socket flags.
pub fn gate_security_boundary_dominance(
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let has_non_hazard_sink = check_socket_hazards_sql(store, violations)?;
    if !has_non_hazard_sink || count_kind(store, EDGE_IDX_SEC_ENTRY)? == 0 {
        return Ok(());
    }
    let csr = PackedCsrGraph::from_sqlite(store)?;
    csr.verify_revision(store)?;
    check_validator_dominance_bfs(&csr, violations);
    Ok(())
}

fn count_kind(store: &SqliteHyperGraph, kind: &str) -> io::Result<i64> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_COUNT_EDGES_BY_KIND)
        .map_err(err_io)?;
    stmt.query_row(rusqlite::params![kind.as_bytes()], |r| r.get::<_, i64>(0))
        .map_err(err_io)
}

fn check_socket_hazards_sql(
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) -> io::Result<bool> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_IDX_SEC_SINK.as_bytes()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err_io)?;
    let mut has_non_hazard_sink = false;
    for row in rows {
        let (file_key, sink_key) = row.map_err(err_io)?;
        if let Some(rest) = sink_key.strip_prefix("socket_hazard:") {
            let rel = file_key.strip_prefix("file:").unwrap_or(&file_key);
            let rule = if rest.starts_with("missing_sock_cloexec") {
                "socket_cloexec"
            } else {
                "socket_nosignal"
            };
            violations.push(GateViolation {
                rule: rule.to_string(),
                subject: rel.to_string(),
                detail: format!("POSIX socket hardening violation ({rest})"),
            });
        } else {
            has_non_hazard_sink = true;
        }
    }
    Ok(has_non_hazard_sink)
}

fn check_validator_dominance_bfs(csr: &PackedCsrGraph, violations: &mut Vec<GateViolation>) {
    let (mut entries, mut validators, mut sinks) = (
        BTreeMap::<u32, String>::new(),
        BTreeSet::<u32>::new(),
        BTreeSet::<u32>::new(),
    );
    for (e_ord_usize, &kind) in csr.edge_kinds.iter().enumerate() {
        let e_ord = u32::try_from(e_ord_usize).unwrap_or(0);
        if csr.is_edge_deleted(e_ord) {
            continue;
        }
        let Some((f_ord, s_ord)) = edge_slot_ords_1_2(csr, e_ord) else {
            continue;
        };
        match kind {
            edge_kind::IDX_SEC_ENTRY => {
                entries.insert(s_ord, csr.node_keys[f_ord as usize].clone());
            }
            edge_kind::IDX_SEC_VALIDATOR => {
                validators.insert(s_ord);
            }
            edge_kind::IDX_SEC_SINK
                if !csr.node_keys[s_ord as usize].starts_with("socket_hazard:") =>
            {
                sinks.insert(s_ord);
            }
            _ => {}
        }
    }
    for (entry_ord, file_key) in entries {
        if validators.contains(&entry_ord) {
            continue;
        }
        let rel = file_key.strip_prefix("file:").unwrap_or(&file_key);
        let entry_name = &csr.node_keys[entry_ord as usize];
        for sink_ord in bfs_without_validators(csr, entry_ord, &validators, &sinks) {
            let sink_name = &csr.node_keys[sink_ord as usize];
            violations.push(GateViolation {
                rule: "security_boundary_dominance".to_string(),
                subject: format!("{rel}::{entry_name}"),
                detail: format!("validator-deleted path reaches sink `{sink_name}`"),
            });
        }
    }
}

fn bfs_without_validators(
    csr: &PackedCsrGraph,
    start: u32,
    validators: &BTreeSet<u32>,
    sinks: &BTreeSet<u32>,
) -> BTreeSet<u32> {
    let (mut visited, mut reached, mut queue) = (BTreeSet::new(), BTreeSet::new(), VecDeque::new());
    visited.insert(start);
    queue.push_back(start);
    while let Some(u) = queue.pop_front() {
        for (e_ord, pos) in csr.edges_for_node_of_kind(u, edge_kind::IDX_CALL) {
            if pos != 1 {
                continue;
            }
            for &(v, vpos) in csr.effective_nodes_for_edge(e_ord) {
                if vpos != 2 || validators.contains(&v) {
                    continue;
                }
                if sinks.contains(&v) {
                    reached.insert(v);
                }
                if visited.insert(v) {
                    queue.push_back(v);
                }
            }
        }
    }
    reached
}

fn edge_slot_ords_1_2(csr: &PackedCsrGraph, e_ord: u32) -> Option<(u32, u32)> {
    let (mut s1, mut s2) = (None, None);
    for &(n_ord, pos) in csr.effective_nodes_for_edge(e_ord) {
        if pos == 1 {
            s1 = Some(n_ord);
        } else if pos == 2 {
            s2 = Some(n_ord);
        }
    }
    Some((s1?, s2?))
}

fn update_brace_depth(mut depth: usize, line: &str) -> usize {
    for b in line.bytes() {
        if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth = depth.saturating_sub(1);
        }
    }
    depth
}

fn extract_fn_decl(line: &str, is_rust: bool) -> Option<String> {
    if is_rust {
        let name: String = line
            .split("fn ")
            .nth(1)?
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        return (!name.is_empty()).then_some(name);
    }
    if line.starts_with('#') || line.ends_with(';') || !line.contains('(') {
        return None;
    }
    let name = line
        .split('(')
        .next()?
        .trim()
        .split(|c: char| c.is_ascii_whitespace() || c == '*')
        .rfind(|s| !s.is_empty())?;
    (!is_control_keyword(name) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then(|| name.to_string())
}

fn extract_call_names(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b'(' || idx == 0 {
            continue;
        }
        let mut start = idx;
        while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
            start -= 1;
        }
        if start < idx && !bytes[start].is_ascii_digit() {
            out.push(line[start..idx].to_string());
        }
    }
    out
}

fn is_control_keyword(name: &str) -> bool {
    matches!(
        name,
        "if" | "for"
            | "while"
            | "switch"
            | "match"
            | "return"
            | "sizeof"
            | "else"
            | "fn"
            | "pub"
            | "let"
            | "static"
    )
}
