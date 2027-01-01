//! Unified PIR fact, purity, read-only borrow, ownership, and SCC analysis (`R25`, `R31`, `C13`, `46.5`).
#![allow(clippy::struct_excessive_bools)]
//!
//! Computes sound per-function facts across strongly connected components (Tarjan SCC):
//! - Complete builtin purity catalog (unknown/external callees default to impure)
//! - Transitive user-function purity (one impure member taints the entire SCC)
//! - Read-only non-escaping parameter borrows (eliminates redundant `pv_share`/`pv_clone` across
//!   native C11, LLVM IR, GPU, VM, WASM, container, and embedded targets)
//! - Bounded integer return ranges with widening at the iteration limit.

use crate::value_facts::{IntRange, compute_scc_return_ranges};
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use std::collections::{BTreeMap, BTreeSet};

/// Effect classification for builtins and user functions (`R25`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectClass {
    /// Zero side effects and deterministic; eligible for CSE, LICM, and reordering.
    Pure,
    /// Reads shared state without mutating it.
    ReadOnly,
    /// Mutates external state, performs I/O, or has unknown external behavior.
    Impure,
}

/// Explicit builtin purity lookup (`20.2`, `R25`).
///
/// Returns `Some(EffectClass)` for every cataloged PRPL builtin and `std/*` export,
/// and `None` for unknown or external callees (which [`classify_builtin`] fails closed to `Impure`).
#[must_use]
pub fn classify_builtin_explicit(name: &str) -> Option<EffectClass> {
    if let Some(eff) = classify_core_builtin(name) {
        return Some(eff);
    }
    classify_std_module_builtin(name)
}

/// Complete builtin purity catalog (`R25`). Unknown or external callees default to [`EffectClass::Impure`].
#[must_use]
pub fn classify_builtin(name: &str) -> EffectClass {
    classify_builtin_explicit(name).unwrap_or(EffectClass::Impure)
}

fn classify_core_builtin(name: &str) -> Option<EffectClass> {
    match name {
        "abs" | "min" | "max" | "clamp" | "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos"
        | "atan" | "atan2" | "exp" | "ln" | "log" | "log2" | "log10" | "pow" | "floor" | "ceil"
        | "round" | "trunc" | "div" | "int" | "float" | "decimal" | "text" | "bool" | "len"
        | "byte_len" | "dot_i8" | "norm2_i8" | "sum" | "mean" | "map" | "filter" | "take"
        | "collect" | "first" | "sort" | "upper" | "lower" | "range" | "is_ok" | "is_err"
        | "sizeof" | "offsetof" | "crc32" | "fill" | "matmul" | "any" | "assume" => {
            Some(EffectClass::Pure)
        }
        "env" | "now" | "now_ms" | "now_ns" => Some(EffectClass::ReadOnly),
        "print" | "read" | "read_line" | "read_lines" | "read_chunks" | "write" | "write_csv"
        | "write_psv" | "write_tsv" | "write_json" | "write_jsonl" | "open" | "create"
        | "close" | "assert" | "sleep" | "alloc_bytes" => Some(EffectClass::Impure),
        _ => None,
    }
}

fn classify_std_module_builtin(name: &str) -> Option<EffectClass> {
    let (module, op) = name.split_once('.')?;
    match module {
        "math" | "fixed" | "stats" | "linalg" | "fft" | "signal" | "interpolate" | "sparse"
        | "spatial" | "ndimage" | "integrate" | "optimize" | "sort" | "search" | "bits"
        | "text" | "decimal" | "iso" | "map" | "graph" | "path" | "set" | "buf" | "bytes"
        | "bpe" | "encoding" | "csv" | "data" | "json" | "html" | "regex" | "compress" | "ui"
        | "pqc" | "cert" | "crypto" => Some(classify_mostly_pure_module(module, op)),
        "time" => Some(match op {
            "now" | "now_ms" | "now_ns" | "local_zone" => EffectClass::ReadOnly,
            "sleep" | "sleep_ms" => EffectClass::Impure,
            _ => EffectClass::Pure,
        }),
        "array" => Some(match op {
            "load_npy" | "save_npy" | "load_npz" | "save_npz" => EffectClass::Impure,
            _ => EffectClass::Pure,
        }),
        "frame" => Some(match op {
            "read_csv" | "write_csv" | "read_parquet" | "write_parquet" | "read_json"
            | "write_json" => EffectClass::Impure,
            _ => EffectClass::Pure,
        }),
        "board" => Some(match op {
            "get" | "keys" | "has" => EffectClass::ReadOnly,
            _ => EffectClass::Impure,
        }),
        "plot" | "queue" | "meta" | "once" | "hid" | "usb" | "sdio" | "ram" | "ble" | "wifi"
        | "mqtt" | "coap" | "quic" | "grpc" | "rpc" | "http" | "net" | "db" | "fs" | "os"
        | "mem" | "pool" | "gpu" | "testing" | "probe" | "log" => Some(EffectClass::Impure),
        _ => None,
    }
}

fn classify_mostly_pure_module(module: &str, op: &str) -> EffectClass {
    match (module, op) {
        ("crypto", "random_bytes" | "ed25519_keygen" | "x25519_keygen")
        | ("iso", "uuid_v4" | "ulid_new")
        | ("pqc", "ml_kem_768_keygen" | "ml_dsa_65_keygen" | "slh_dsa_keygen")
        | ("ui", "term_width" | "term_height") => EffectClass::Impure,
        _ => EffectClass::Pure,
    }
}

/// Unified per-function analysis facts consumed by `prpl-opt` and all target backends.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FnFacts {
    /// Effect class of the function across its entire SCC.
    pub effect: Option<EffectClass>,
    /// True when the function is provably pure (safe for CSE/LICM/reordering).
    pub is_pure: bool,
    /// True when automatically inferred as hot (called inside a loop nest).
    pub is_auto_hot: bool,
    /// True when automatically inferred as cold (only called on error/exit paths).
    pub is_auto_cold: bool,
    /// Per-parameter read-only borrow flag: true when parameter `i` is never mutated,
    /// never returned, never stored into another container/board, and never passed to
    /// an escaping/mutating callee. Safe to pass without `pv_share`!
    pub readonly_params: Vec<bool>,
    /// Strongly connected component index (Tarjan SCC).
    pub scc_id: usize,
    /// True when the function is part of a recursive cycle.
    pub is_recursive: bool,
    /// Proven integer return range computed across the function's SCC with widening (`20.2`).
    pub return_range: Option<IntRange>,
}

/// Cross-module callee summary imported from `prpl-query` (`prpl-hypergraph.sqlite`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalCalleeFact {
    /// Proven effect class of the external callee.
    pub effect: EffectClass,
    /// Per-parameter read-only non-escaping borrow flags.
    pub readonly_params: Vec<bool>,
}

/// Cross-module callee summary table keyed by symbol or qualified function key.
pub type ExternalSummaries = BTreeMap<String, ExternalCalleeFact>;

/// Load cross-module callee purity/borrow summaries from `prpl-hypergraph.sqlite`.
///
/// Fails closed to an empty map if `db_path` does not exist or cannot be queried.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn load_hypergraph_summaries(db_path: &std::path::Path) -> ExternalSummaries {
    if !db_path.is_file() {
        return ExternalSummaries::new();
    }
    let Ok(store) = prpl_query::SqliteHyperGraph::open(db_path) else {
        return ExternalSummaries::new();
    };
    let Ok(raw) = store.query_callee_summaries() else {
        return ExternalSummaries::new();
    };
    raw.into_iter()
        .map(|(key, summary)| {
            let effect = if summary.is_pure {
                EffectClass::Pure
            } else if summary.is_readonly {
                EffectClass::ReadOnly
            } else {
                EffectClass::Impure
            };
            (
                key,
                ExternalCalleeFact {
                    effect,
                    readonly_params: summary.readonly_params,
                },
            )
        })
        .collect()
}

/// Module-wide PIR fact catalog (`R31`, `C13`).
#[derive(Debug, Clone, Default)]
pub struct ModuleFacts {
    /// Per-function facts keyed by PIR function name.
    pub functions: BTreeMap<String, FnFacts>,
    /// Tarjan SCC groups in reverse topological order (callees before callers).
    pub sccs: Vec<Vec<String>>,
    /// Reverse call graph (`callee -> callers`) for selective downstream invalidation (`20.2`).
    pub reverse_call_graph: BTreeMap<String, BTreeSet<String>>,
    /// Cross-module callee summaries loaded from `prpl-hypergraph.sqlite`.
    pub external_callees: ExternalSummaries,
}

impl ModuleFacts {
    /// Compute unified PIR facts for every function in `module`.
    #[must_use]
    pub fn analyze(module: &PirModule) -> Self {
        Self::analyze_with_external(module, &ExternalSummaries::new())
    }

    /// Compute unified PIR facts for `module` enriched with cross-module hypergraph summaries.
    #[must_use]
    pub fn analyze_with_external(module: &PirModule, external: &ExternalSummaries) -> Self {
        let fn_map: BTreeMap<&str, &PirFn> = module
            .functions
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect();

        let mut call_graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut reverse_call_graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut loop_callees: BTreeSet<String> = BTreeSet::new();
        for f in &module.functions {
            let mut callees = BTreeSet::new();
            collect_callees_stmts(&f.body, &mut callees, &mut loop_callees);
            for callee in &callees {
                reverse_call_graph
                    .entry(callee.clone())
                    .or_default()
                    .insert(f.name.clone());
            }
            call_graph.insert(f.name.clone(), callees);
        }
        let mut main_callees = BTreeSet::new();
        collect_callees_stmts(&module.main_stmts, &mut main_callees, &mut loop_callees);

        let sccs = tarjan_sccs(&call_graph);
        let mut facts = BTreeMap::new();

        for (scc_id, members) in sccs.iter().enumerate() {
            let is_recursive = members.len() > 1
                || members
                    .first()
                    .is_some_and(|m| call_graph.get(m).is_some_and(|cs| cs.contains(m)));
            let scc_set: BTreeSet<&str> = members.iter().map(String::as_str).collect();
            let scc_effect =
                compute_scc_effect(members, &fn_map, &call_graph, &scc_set, &facts, external);
            let scc_ranges = compute_scc_return_ranges(members, &fn_map, &facts);

            for name in members {
                let Some(f) = fn_map.get(name.as_str()) else {
                    continue;
                };
                let readonly_params = compute_readonly_params(f, &facts, external);
                let is_auto_hot = f.markers.is_hot || loop_callees.contains(name);
                let is_auto_cold =
                    f.markers.is_cold || (!is_auto_hot && body_always_exits(&f.body));
                facts.insert(
                    name.clone(),
                    FnFacts {
                        effect: Some(scc_effect),
                        is_pure: scc_effect == EffectClass::Pure || f.markers.is_pure,
                        is_auto_hot,
                        is_auto_cold,
                        readonly_params,
                        scc_id,
                        is_recursive,
                        return_range: scc_ranges.get(name).copied().flatten(),
                    },
                );
            }
        }

        Self {
            functions: facts,
            sccs,
            reverse_call_graph,
            external_callees: external.clone(),
        }
    }

    /// Compute the selective set of functions invalidated when `changed_fns` change (`20.2`).
    ///
    /// Includes every changed function, all peers in its SCC, and all transitive callers,
    /// leaving unrelated functions and SCCs untouched.
    #[must_use]
    pub fn affected_by_change(&self, changed_fns: &[&str]) -> BTreeSet<String> {
        let mut affected = BTreeSet::new();
        let mut queue: Vec<String> = Vec::new();
        for &name in changed_fns {
            if affected.insert(name.to_owned()) {
                queue.push(name.to_owned());
            }
            if let Some(ff) = self.functions.get(name)
                && let Some(members) = self.sccs.get(ff.scc_id)
            {
                for peer in members {
                    if affected.insert(peer.clone()) {
                        queue.push(peer.clone());
                    }
                }
            }
        }
        while let Some(callee) = queue.pop() {
            if let Some(callers) = self.reverse_call_graph.get(&callee) {
                for caller in callers {
                    if affected.insert(caller.clone()) {
                        queue.push(caller.clone());
                    }
                }
            }
        }
        affected
    }

    /// Write compiler-inferred facts into every [`PirFn::markers`] so all backends
    /// (C11, LLVM, GPU, VM, WASM, containers, embedded) consume one shared catalog.
    pub fn annotate(&self, module: &mut PirModule) {
        for f in &mut module.functions {
            if let Some(ff) = self.functions.get(&f.name) {
                f.markers.inferred_pure = ff.is_pure;
                f.markers.inferred_hot = ff.is_auto_hot;
                f.markers.inferred_cold = ff.is_auto_cold;
                f.markers.readonly_params.clone_from(&ff.readonly_params);
                let is_hot = f.markers.is_hot || ff.is_auto_hot;
                let is_cold = (f.markers.is_cold || ff.is_auto_cold) && !is_hot;
                f.markers.cluster_id = is_hot.then(|| u32::try_from(ff.scc_id).unwrap_or(u32::MAX));
                f.markers.idiom_mask = compute_idiom_mask(f, ff, is_cold);
            }
        }
    }

    /// True when calling `callee` is provably pure (no side effects).
    #[must_use]
    pub fn is_callee_pure(&self, callee: &str) -> bool {
        if let Some(f) = self.functions.get(callee) {
            return f.is_pure;
        }
        if let Some(ext) = self.external_callees.get(callee) {
            return ext.effect == EffectClass::Pure;
        }
        classify_builtin(callee) == EffectClass::Pure
    }

    /// True when parameter `idx` of `callee` is a proven read-only non-escaping borrow.
    #[must_use]
    pub fn is_param_readonly(&self, callee: &str, idx: usize) -> bool {
        if let Some(f) = self.functions.get(callee) {
            return f.readonly_params.get(idx).copied().unwrap_or(false);
        }
        self.external_callees
            .get(callee)
            .and_then(|ext| ext.readonly_params.get(idx).copied())
            .unwrap_or(false)
    }
}

fn compute_scc_effect(
    members: &[String],
    fn_map: &BTreeMap<&str, &PirFn>,
    call_graph: &BTreeMap<String, BTreeSet<String>>,
    scc_set: &BTreeSet<&str>,
    resolved: &BTreeMap<String, FnFacts>,
    external: &ExternalSummaries,
) -> EffectClass {
    let mut worst = EffectClass::Pure;
    for name in members {
        let Some(f) = fn_map.get(name.as_str()) else {
            return EffectClass::Impure;
        };
        // Preserve async suspension, distributed @stage, @isolate, and @checkpoint boundaries.
        if f.is_generator
            || f.wait_kind == prpl_types::WaitKind::MayWait
            || f.stage_name.is_some()
            || f.is_isolated
            || f.is_checkpoint
            || f.mut_params.iter().any(|&m| m)
            || stmts_have_side_effects(&f.body)
        {
            return EffectClass::Impure;
        }
        if let Some(callees) = call_graph.get(name) {
            for callee in callees {
                if scc_set.contains(callee.as_str()) {
                    continue;
                }
                let eff = resolved
                    .get(callee)
                    .and_then(|ff| ff.effect)
                    .or_else(|| external.get(callee).map(|ext| ext.effect))
                    .unwrap_or_else(|| classify_builtin(callee));
                worst = join_effect(worst, eff);
                if worst == EffectClass::Impure {
                    return EffectClass::Impure;
                }
            }
        }
    }
    worst
}

const fn join_effect(a: EffectClass, b: EffectClass) -> EffectClass {
    match (a, b) {
        (EffectClass::Impure, _) | (_, EffectClass::Impure) => EffectClass::Impure,
        (EffectClass::ReadOnly, _) | (_, EffectClass::ReadOnly) => EffectClass::ReadOnly,
        (EffectClass::Pure, EffectClass::Pure) => EffectClass::Pure,
    }
}

fn compute_readonly_params(
    f: &PirFn,
    resolved: &BTreeMap<String, FnFacts>,
    external: &ExternalSummaries,
) -> Vec<bool> {
    // Generators, distributed @stage handlers, and @checkpoint frames may suspend; keep conservative.
    if f.is_generator || f.stage_name.is_some() || f.is_checkpoint {
        return vec![false; f.params.len()];
    }
    f.params
        .iter()
        .enumerate()
        .map(|(idx, (name, _))| {
            if f.mut_params.get(idx).copied().unwrap_or(false) {
                return false;
            }
            !param_escapes_or_mutates(&f.body, name, resolved, external)
        })
        .collect()
}

fn body_always_exits(stmts: &[PirStmt]) -> bool {
    matches!(stmts.last(), Some(PirStmt::Exit(_)))
}

fn param_escapes_or_mutates(
    stmts: &[PirStmt],
    param: &str,
    resolved: &BTreeMap<String, FnFacts>,
    external: &ExternalSummaries,
) -> bool {
    for stmt in stmts {
        if stmt_escapes_param(stmt, param, resolved, external) {
            return true;
        }
    }
    false
}

fn stmt_escapes_param(
    stmt: &PirStmt,
    param: &str,
    resolved: &BTreeMap<String, FnFacts>,
    external: &ExternalSummaries,
) -> bool {
    match stmt {
        PirStmt::Let { value, .. } | PirStmt::Return(Some(value)) | PirStmt::Yield(value) => {
            expr_escapes_param(value, param, true, resolved, external)
        }
        PirStmt::Assign { name, value, .. } => {
            name == param || expr_escapes_param(value, param, true, resolved, external)
        }
        PirStmt::AssignTarget { target, value, .. } => {
            expr_escapes_param(target, param, true, resolved, external)
                || expr_escapes_param(value, param, true, resolved, external)
        }
        PirStmt::Return(None) | PirStmt::Skip | PirStmt::Stop | PirStmt::Exit(_) => false,
        PirStmt::Expr(e) => expr_escapes_param(e, param, false, resolved, external),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            expr_escapes_param(cond, param, false, resolved, external)
                || param_escapes_or_mutates(then_body, param, resolved, external)
                || param_escapes_or_mutates(else_body, param, resolved, external)
        }
        PirStmt::ForRange { .. } | PirStmt::ForEach { .. } | PirStmt::MemLimit { .. } => {
            loop_escapes_param(stmt, param, resolved, external)
        }
        other => stmt_mentions_var(other, param),
    }
}

fn stmt_mentions_var(stmt: &PirStmt, target: &str) -> bool {
    struct Finder<'a>(&'a str);
    impl Visitor for Finder<'_> {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            match stmt {
                PirStmt::Assign { name, .. } | PirStmt::ForRecordList { list_var: name, .. }
                    if name == self.0 =>
                {
                    Err(())
                }
                _ => walk_stmt(self, stmt),
            }
        }
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Var(name, _) = expr
                && name == self.0
            {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    Finder(target).stmt(stmt).is_err()
}

fn loop_escapes_param(
    stmt: &PirStmt,
    param: &str,
    resolved: &BTreeMap<String, FnFacts>,
    external: &ExternalSummaries,
) -> bool {
    match stmt {
        PirStmt::ForRange {
            start, end, body, ..
        } => {
            expr_escapes_param(start, param, false, resolved, external)
                || expr_escapes_param(end, param, false, resolved, external)
                || param_escapes_or_mutates(body, param, resolved, external)
        }
        PirStmt::ForEach { iter, body, .. } => {
            expr_escapes_param(iter, param, false, resolved, external)
                || param_escapes_or_mutates(body, param, resolved, external)
        }
        PirStmt::MemLimit { body, .. } => param_escapes_or_mutates(body, param, resolved, external),
        _ => true,
    }
}

fn expr_escapes_param(
    expr: &PirExpr,
    param: &str,
    escaping_context: bool,
    resolved: &BTreeMap<String, FnFacts>,
    external: &ExternalSummaries,
) -> bool {
    match expr {
        PirExpr::Var(name, _) => escaping_context && name == param,
        PirExpr::ListLen(_)
        | PirExpr::Field { .. }
        | PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Text(_)
        | PirExpr::Null => false,
        PirExpr::Unary { expr: inner, .. } => {
            expr_escapes_param(inner, param, false, resolved, external)
        }
        PirExpr::Binary { left, right, .. }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        } => {
            expr_escapes_param(left, param, false, resolved, external)
                || expr_escapes_param(right, param, false, resolved, external)
        }
        PirExpr::Call { callee, args, .. } => {
            call_escapes_param(callee, args, param, resolved, external)
        }
        PirExpr::List { items, .. } => items
            .iter()
            .any(|(_, item)| expr_escapes_param(item, param, true, resolved, external)),
        PirExpr::CheckContract { expr: inner, .. } | PirExpr::CheckRecord { expr: inner, .. } => {
            expr_escapes_param(inner, param, escaping_context, resolved, external)
        }
        other => expr_mentions_var(other, param),
    }
}

fn call_escapes_param(
    callee: &str,
    args: &[PirExpr],
    param: &str,
    resolved: &BTreeMap<String, FnFacts>,
    external: &ExternalSummaries,
) -> bool {
    let pure_builtin = matches!(
        classify_builtin(callee),
        EffectClass::Pure | EffectClass::ReadOnly
    );
    args.iter().enumerate().any(|(i, arg)| {
        let arg_escapes = if pure_builtin {
            false
        } else {
            !resolved
                .get(callee)
                .and_then(|ff| ff.readonly_params.get(i).copied())
                .or_else(|| {
                    external
                        .get(callee)
                        .and_then(|ext| ext.readonly_params.get(i).copied())
                })
                .unwrap_or(false)
        };
        expr_escapes_param(arg, param, arg_escapes, resolved, external)
    })
}

fn expr_mentions_var(expr: &PirExpr, target: &str) -> bool {
    struct Finder<'a>(&'a str);
    impl prpl_pir::visit::Visitor for Finder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Var(name, _) = expr
                && name == self.0
            {
                return Err(());
            }
            prpl_pir::visit::walk_expr(self, expr)
        }
    }
    prpl_pir::visit::walk_expr(&mut Finder(target), expr).is_err()
}

fn stmts_have_side_effects(stmts: &[PirStmt]) -> bool {
    struct SideEffectFinder;
    impl Visitor for SideEffectFinder {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            match stmt {
                PirStmt::Print(_)
                | PirStmt::Exit(_)
                | PirStmt::Defer(_)
                | PirStmt::LoadCsv { .. } => Err(()),
                _ => walk_stmt(self, stmt),
            }
        }
    }
    SideEffectFinder.block(stmts).is_err()
}

fn collect_callees_stmts(
    stmts: &[PirStmt],
    out: &mut BTreeSet<String>,
    loop_out: &mut BTreeSet<String>,
) {
    struct CalleeCollector<'a> {
        loop_depth: usize,
        out: &'a mut BTreeSet<String>,
        loop_out: &'a mut BTreeSet<String>,
    }

    impl Visitor for CalleeCollector<'_> {
        type Break = ();

        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            match stmt {
                PirStmt::ForRange {
                    start, end, body, ..
                }
                | PirStmt::CapFor {
                    start, end, body, ..
                } => {
                    let _ = self.pair(start, end);
                    self.loop_depth += 1;
                    let _ = self.block(body);
                    self.loop_depth -= 1;
                    Ok(())
                }
                PirStmt::ForEach { iter, body, .. } => {
                    let _ = self.expr(iter);
                    self.loop_depth += 1;
                    let _ = self.block(body);
                    self.loop_depth -= 1;
                    Ok(())
                }
                PirStmt::While { cond, body } => {
                    self.loop_depth += 1;
                    let _ = self.expr(cond);
                    let _ = self.block(body);
                    self.loop_depth -= 1;
                    Ok(())
                }
                PirStmt::Forever { body } | PirStmt::ForRecordList { body, .. } => {
                    self.loop_depth += 1;
                    let _ = self.block(body);
                    self.loop_depth -= 1;
                    Ok(())
                }
                _ => walk_stmt(self, stmt),
            }
        }

        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Call { callee, .. } = expr {
                self.out.insert(callee.clone());
                if self.loop_depth > 0 {
                    self.loop_out.insert(callee.clone());
                }
            }
            walk_expr(self, expr)
        }
    }

    let _ = CalleeCollector {
        loop_depth: 0,
        out,
        loop_out,
    }
    .block(stmts);
}

struct TarjanState<'a> {
    graph: &'a BTreeMap<String, BTreeSet<String>>,
    index: usize,
    indices: BTreeMap<String, usize>,
    lowlink: BTreeMap<String, usize>,
    stack: Vec<String>,
    on_stack: BTreeSet<String>,
    sccs: Vec<Vec<String>>,
}

fn tarjan_sccs(graph: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut state = TarjanState {
        graph,
        index: 0,
        indices: BTreeMap::new(),
        lowlink: BTreeMap::new(),
        stack: Vec::new(),
        on_stack: BTreeSet::new(),
        sccs: Vec::new(),
    };
    for node in graph.keys() {
        if !state.indices.contains_key(node) {
            strongconnect(&mut state, node);
        }
    }
    state.sccs
}

fn strongconnect(st: &mut TarjanState<'_>, v: &str) {
    let idx = st.index;
    st.index += 1;
    st.indices.insert(v.to_owned(), idx);
    st.lowlink.insert(v.to_owned(), idx);
    st.stack.push(v.to_owned());
    st.on_stack.insert(v.to_owned());

    if let Some(neighbors) = st.graph.get(v) {
        for w in neighbors {
            if !st.graph.contains_key(w) {
                continue;
            }
            if !st.indices.contains_key(w) {
                strongconnect(st, w);
                let low_w = st.lowlink[w];
                let low_v = st.lowlink.get_mut(v).expect("visited");
                if low_w < *low_v {
                    *low_v = low_w;
                }
            } else if st.on_stack.contains(w) {
                let idx_w = st.indices[w];
                let low_v = st.lowlink.get_mut(v).expect("visited");
                if idx_w < *low_v {
                    *low_v = idx_w;
                }
            }
        }
    }

    if st.lowlink[v] == st.indices[v] {
        let mut comp = Vec::new();
        while let Some(w) = st.stack.pop() {
            st.on_stack.remove(&w);
            let done = w == v;
            comp.push(w);
            if done {
                break;
            }
        }
        st.sccs.push(comp);
    }
}

fn compute_idiom_mask(f: &PirFn, ff: &FnFacts, is_cold: bool) -> u32 {
    #[derive(Default)]
    struct IdiomScanner {
        has_loop: bool,
        has_call: bool,
        has_simd: bool,
    }
    impl Visitor for IdiomScanner {
        type Break = std::convert::Infallible;
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
            if matches!(
                stmt,
                PirStmt::ForRange { .. }
                    | PirStmt::ForEach { .. }
                    | PirStmt::While { .. }
                    | PirStmt::Forever { .. }
            ) {
                self.has_loop = true;
            }
            walk_stmt(self, stmt)
        }
        fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
            if let PirExpr::Call { callee, .. } = expr {
                self.has_call = true;
                if matches!(
                    callee.as_str(),
                    "dot_i8" | "norm2_i8" | "matmul" | "simd_dot" | "centered_sq8_dot"
                ) {
                    self.has_simd = true;
                }
            } else if let PirExpr::MethodCall { method, .. } = expr {
                self.has_call = true;
                if matches!(method.as_str(), "dot_i8" | "matmul" | "simd_dot") {
                    self.has_simd = true;
                }
            }
            walk_expr(self, expr)
        }
    }
    let mut scan = IdiomScanner::default();
    let Ok(()) = scan.block(&f.body);
    let mut mask = 0u32;
    if scan.has_loop {
        mask |= prpl_pir::CompilerMarkers::IDIOM_LOOP;
    }
    if ff.is_pure && !scan.has_call {
        mask |= prpl_pir::CompilerMarkers::IDIOM_PURE_LEAF;
    }
    if is_cold {
        mask |= prpl_pir::CompilerMarkers::IDIOM_IO_COLD;
    }
    if ff.is_recursive {
        mask |= prpl_pir::CompilerMarkers::IDIOM_RECURSIVE;
    }
    if scan.has_simd {
        mask |= prpl_pir::CompilerMarkers::IDIOM_SIMD_PACKED;
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::{EffectClass, ModuleFacts, classify_builtin, classify_builtin_explicit};
    use crate::value_facts::IntRange;
    use prpl_pir::lower_program;
    use prpl_syntax::parse;

    #[test]
    fn classifies_all_std_math_and_science_modules_as_pure_except_io() {
        for name in [
            "math.gamma",
            "stats.mean",
            "linalg.solve",
            "fft.rfft",
            "signal.lfilter",
            "interpolate.linear",
            "sparse.spmv",
            "spatial.kdtree",
            "ndimage.gaussian",
            "integrate.quad",
            "optimize.brentq",
            "array.matmul",
            "frame.filter",
        ] {
            assert_eq!(classify_builtin(name), EffectClass::Pure, "{name}");
        }
        for io_op in [
            "array.load_npy",
            "array.save_npy",
            "frame.read_csv",
            "frame.write_parquet",
            "plot.save_png",
        ] {
            assert_eq!(classify_builtin(io_op), EffectClass::Impure, "{io_op}");
        }
    }

    #[test]
    fn exhaustive_stdlib_builtin_catalog_classification_and_fail_closed_unknown() {
        let all_names = prpl_check::all_stdlib_builtin_names();
        assert!(!all_names.is_empty());
        let missing: Vec<String> = all_names
            .into_iter()
            .filter(|name| classify_builtin_explicit(name).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "builtins missing explicit EffectClass classification: {missing:?}"
        );
        for unknown in ["ffi.custom_call", "unknown_builtin", "external_mod.op"] {
            assert_eq!(classify_builtin_explicit(unknown), None);
            assert_eq!(classify_builtin(unknown), EffectClass::Impure);
        }
    }

    #[test]
    fn cyclic_scc_converges_with_widening_and_invalidates_selectively() {
        let src = concat!(
            "fn ping(n: int): int {\n",
            "    if n <= 0 { return 0 }\n",
            "    return pong(n - 1) + 1\n",
            "}\n",
            "fn pong(n: int): int {\n",
            "    if n <= 0 { return 0 }\n",
            "    return ping(n - 1) + 1\n",
            "}\n",
            "fn caller(n: int): int { return ping(n) }\n",
            "fn unrelated(x: int): int { return x + 7 }\n",
        );
        let parsed = parse(src, "scc.prpl");
        let checked = prpl_check::check_program(&parsed.program, "scc.prpl");
        let pir = lower_program(&parsed.program, &checked);
        let facts = ModuleFacts::analyze(&pir);

        assert!(facts.functions["ping"].is_recursive);
        assert!(facts.functions["pong"].is_recursive);
        assert_eq!(
            facts.functions["ping"].scc_id,
            facts.functions["pong"].scc_id
        );
        assert_eq!(
            facts.functions["ping"].return_range,
            Some(IntRange {
                min: Some(0),
                max: None
            })
        );
        let affected = facts.affected_by_change(&["pong"]);
        assert!(affected.contains("pong"));
        assert!(affected.contains("ping"));
        assert!(affected.contains("caller"));
        assert!(!affected.contains("unrelated"));
    }
}
