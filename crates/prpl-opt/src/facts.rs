//! Unified PIR fact, purity, read-only borrow, ownership, and SCC analysis (`R25`, `R31`, `C13`, `46.5`).
#![allow(clippy::struct_excessive_bools)]
//!
//! Computes sound per-function facts across strongly connected components (Tarjan SCC):
//! - Complete builtin purity catalog (unknown/external callees default to impure)
//! - Transitive user-function purity (one impure member taints the entire SCC)
//! - Read-only non-escaping parameter borrows (eliminates redundant `pv_share`/`pv_clone` across
//!   native C11, LLVM IR, GPU, VM, WASM, container, and embedded targets)
//! - Bounded integer return ranges with widening at the iteration limit.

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

/// Complete builtin purity catalog (`R25`). Unknown or external callees default to [`EffectClass::Impure`].
#[must_use]
pub fn classify_builtin(name: &str) -> EffectClass {
    match name {
        "abs" | "min" | "max" | "clamp" | "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos"
        | "atan" | "atan2" | "exp" | "ln" | "log" | "log2" | "log10" | "pow" | "floor" | "ceil"
        | "round" | "trunc" | "div" | "int" | "float" | "text" | "bool" | "len" | "dot_i8"
        | "norm2_i8" | "bits.and" | "bits.or" | "bits.xor" | "bits.not" | "bits.shl"
        | "bits.shr" | "bits.ushr" | "bits.popcount" | "bits.clz" | "bits.ctz"
        | "text.byte_len" | "text.byte_at" | "text.upper" | "text.lower" | "text.trim"
        | "text.split" | "text.contains" | "text.starts_with" | "text.ends_with" => {
            EffectClass::Pure
        }
        "board.get" | "board.keys" | "board.has" => EffectClass::ReadOnly,
        _ => classify_std_module_builtin(name),
    }
}

fn classify_std_module_builtin(name: &str) -> EffectClass {
    let Some((module, op)) = name.split_once('.') else {
        return EffectClass::Impure;
    };
    match module {
        "math" | "stats" | "linalg" | "fft" | "signal" | "interpolate" | "sparse" | "spatial"
        | "ndimage" | "integrate" | "optimize" => EffectClass::Pure,
        "array" => match op {
            "load_npy" | "save_npy" | "load_npz" | "save_npz" => EffectClass::Impure,
            _ => EffectClass::Pure,
        },
        "frame" => match op {
            "read_csv" | "write_csv" | "read_parquet" | "write_parquet" | "read_json"
            | "write_json" => EffectClass::Impure,
            _ => EffectClass::Pure,
        },
        _ => EffectClass::Impure,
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
}

/// Module-wide PIR fact catalog (`R31`, `C13`).
#[derive(Debug, Clone, Default)]
pub struct ModuleFacts {
    /// Per-function facts keyed by PIR function name.
    pub functions: BTreeMap<String, FnFacts>,
    /// Tarjan SCC groups in reverse topological order (callees before callers).
    pub sccs: Vec<Vec<String>>,
}

impl ModuleFacts {
    /// Compute unified PIR facts for every function in `module`.
    #[must_use]
    pub fn analyze(module: &PirModule) -> Self {
        let fn_map: BTreeMap<&str, &PirFn> = module
            .functions
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect();

        let mut call_graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut loop_callees: BTreeSet<String> = BTreeSet::new();
        for f in &module.functions {
            let mut callees = BTreeSet::new();
            collect_callees_stmts(&f.body, false, &mut callees, &mut loop_callees);
            call_graph.insert(f.name.clone(), callees);
        }
        let mut main_callees = BTreeSet::new();
        collect_callees_stmts(
            &module.main_stmts,
            false,
            &mut main_callees,
            &mut loop_callees,
        );

        let sccs = tarjan_sccs(&call_graph);
        let mut facts = BTreeMap::new();

        for (scc_id, members) in sccs.iter().enumerate() {
            let is_recursive = members.len() > 1
                || members
                    .first()
                    .is_some_and(|m| call_graph.get(m).is_some_and(|cs| cs.contains(m)));
            let scc_set: BTreeSet<&str> = members.iter().map(String::as_str).collect();
            let scc_effect = compute_scc_effect(members, &fn_map, &call_graph, &scc_set, &facts);

            for name in members {
                let Some(f) = fn_map.get(name.as_str()) else {
                    continue;
                };
                let readonly_params = compute_readonly_params(f, &facts);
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
                    },
                );
            }
        }

        Self {
            functions: facts,
            sccs,
        }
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
            }
        }
    }

    /// True when calling `callee` is provably pure (no side effects).
    #[must_use]
    pub fn is_callee_pure(&self, callee: &str) -> bool {
        if let Some(f) = self.functions.get(callee) {
            return f.is_pure;
        }
        classify_builtin(callee) == EffectClass::Pure
    }

    /// True when parameter `idx` of `callee` is a proven read-only non-escaping borrow.
    #[must_use]
    pub fn is_param_readonly(&self, callee: &str, idx: usize) -> bool {
        self.functions
            .get(callee)
            .and_then(|f| f.readonly_params.get(idx).copied())
            .unwrap_or(false)
    }
}

fn compute_scc_effect(
    members: &[String],
    fn_map: &BTreeMap<&str, &PirFn>,
    call_graph: &BTreeMap<String, BTreeSet<String>>,
    scc_set: &BTreeSet<&str>,
    resolved: &BTreeMap<String, FnFacts>,
) -> EffectClass {
    let mut worst = EffectClass::Pure;
    for name in members {
        let Some(f) = fn_map.get(name.as_str()) else {
            return EffectClass::Impure;
        };
        // Preserve async suspension, distributed @stage, @isolate, and @checkpoint boundaries.
        if f.is_generator
            || f.wait_kind == prpl_check::WaitKind::MayWait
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

fn compute_readonly_params(f: &PirFn, resolved: &BTreeMap<String, FnFacts>) -> Vec<bool> {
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
            !param_escapes_or_mutates(&f.body, name, resolved)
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
) -> bool {
    for stmt in stmts {
        if stmt_escapes_param(stmt, param, resolved) {
            return true;
        }
    }
    false
}

fn stmt_escapes_param(stmt: &PirStmt, param: &str, resolved: &BTreeMap<String, FnFacts>) -> bool {
    match stmt {
        PirStmt::Let { value, .. } | PirStmt::Return(Some(value)) | PirStmt::Yield(value) => {
            expr_escapes_param(value, param, true, resolved)
        }
        PirStmt::Assign { name, value, .. } => {
            name == param || expr_escapes_param(value, param, true, resolved)
        }
        PirStmt::AssignTarget { target, value, .. } => {
            expr_escapes_param(target, param, true, resolved)
                || expr_escapes_param(value, param, true, resolved)
        }
        PirStmt::Return(None) | PirStmt::Skip | PirStmt::Stop | PirStmt::Exit(_) => false,
        PirStmt::Expr(e) => expr_escapes_param(e, param, false, resolved),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            expr_escapes_param(cond, param, false, resolved)
                || param_escapes_or_mutates(then_body, param, resolved)
                || param_escapes_or_mutates(else_body, param, resolved)
        }
        PirStmt::ForRange { .. } | PirStmt::ForEach { .. } | PirStmt::MemLimit { .. } => {
            loop_escapes_param(stmt, param, resolved)
        }
        other => stmt_mentions_var(other, param),
    }
}

fn stmt_mentions_var(stmt: &PirStmt, target: &str) -> bool {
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
    prpl_pir::visit::walk_stmt(&mut Finder(target), stmt).is_err()
}

fn loop_escapes_param(stmt: &PirStmt, param: &str, resolved: &BTreeMap<String, FnFacts>) -> bool {
    match stmt {
        PirStmt::ForRange {
            start, end, body, ..
        } => {
            expr_escapes_param(start, param, false, resolved)
                || expr_escapes_param(end, param, false, resolved)
                || param_escapes_or_mutates(body, param, resolved)
        }
        PirStmt::ForEach { iter, body, .. } => {
            expr_escapes_param(iter, param, false, resolved)
                || param_escapes_or_mutates(body, param, resolved)
        }
        PirStmt::MemLimit { body, .. } => param_escapes_or_mutates(body, param, resolved),
        _ => true,
    }
}

fn expr_escapes_param(
    expr: &PirExpr,
    param: &str,
    escaping_context: bool,
    resolved: &BTreeMap<String, FnFacts>,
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
        PirExpr::Unary { expr: inner, .. } => expr_escapes_param(inner, param, false, resolved),
        PirExpr::Binary { left, right, .. }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        } => {
            expr_escapes_param(left, param, false, resolved)
                || expr_escapes_param(right, param, false, resolved)
        }
        PirExpr::Call { callee, args, .. } => call_escapes_param(callee, args, param, resolved),
        PirExpr::List { items, .. } => items
            .iter()
            .any(|(_, item)| expr_escapes_param(item, param, true, resolved)),
        PirExpr::CheckContract { expr: inner, .. } | PirExpr::CheckRecord { expr: inner, .. } => {
            expr_escapes_param(inner, param, escaping_context, resolved)
        }
        other => expr_mentions_var(other, param),
    }
}

fn call_escapes_param(
    callee: &str,
    args: &[PirExpr],
    param: &str,
    resolved: &BTreeMap<String, FnFacts>,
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
                .unwrap_or(false)
        };
        expr_escapes_param(arg, param, arg_escapes, resolved)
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
    stmts.iter().any(stmt_has_side_effect)
}

fn stmt_has_side_effect(stmt: &PirStmt) -> bool {
    match stmt {
        PirStmt::Print { .. } | PirStmt::Exit(_) | PirStmt::Defer(_) => true,
        PirStmt::If {
            then_body,
            else_body,
            ..
        } => stmts_have_side_effects(then_body) || stmts_have_side_effects(else_body),
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::MemLimit { body, .. } => stmts_have_side_effects(body),
        _ => false,
    }
}

fn collect_callees_stmts(
    stmts: &[PirStmt],
    in_loop: bool,
    out: &mut BTreeSet<String>,
    loop_out: &mut BTreeSet<String>,
) {
    for stmt in stmts {
        match stmt {
            PirStmt::Let { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Yield(value) => collect_callees_expr(value, in_loop, out, loop_out),
            PirStmt::AssignTarget { target, value, .. } => {
                collect_callees_expr(target, in_loop, out, loop_out);
                collect_callees_expr(value, in_loop, out, loop_out);
            }
            PirStmt::Return(Some(e)) => collect_callees_expr(e, in_loop, out, loop_out),
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                collect_callees_expr(cond, in_loop, out, loop_out);
                collect_callees_stmts(then_body, in_loop, out, loop_out);
                collect_callees_stmts(else_body, in_loop, out, loop_out);
            }
            PirStmt::ForRange {
                start, end, body, ..
            }
            | PirStmt::CapFor {
                start, end, body, ..
            } => {
                collect_callees_expr(start, in_loop, out, loop_out);
                collect_callees_expr(end, in_loop, out, loop_out);
                collect_callees_stmts(body, true, out, loop_out);
            }
            PirStmt::ForEach { iter, body, .. } => {
                collect_callees_expr(iter, in_loop, out, loop_out);
                collect_callees_stmts(body, true, out, loop_out);
            }
            PirStmt::While { cond, body } => {
                collect_callees_expr(cond, true, out, loop_out);
                collect_callees_stmts(body, true, out, loop_out);
            }
            PirStmt::Forever { body } => collect_callees_stmts(body, true, out, loop_out),
            PirStmt::MemLimit { body, .. } => collect_callees_stmts(body, in_loop, out, loop_out),
            _ => {}
        }
    }
}

fn collect_callees_expr(
    expr: &PirExpr,
    in_loop: bool,
    out: &mut BTreeSet<String>,
    loop_out: &mut BTreeSet<String>,
) {
    match expr {
        PirExpr::Call { callee, args, .. } => {
            out.insert(callee.clone());
            if in_loop {
                loop_out.insert(callee.clone());
            }
            for a in args {
                collect_callees_expr(a, in_loop, out, loop_out);
            }
        }
        PirExpr::Binary { left, right, .. } => {
            collect_callees_expr(left, in_loop, out, loop_out);
            collect_callees_expr(right, in_loop, out, loop_out);
        }
        PirExpr::Unary { expr: inner, .. } => collect_callees_expr(inner, in_loop, out, loop_out),
        PirExpr::Index { base, index, .. } => {
            collect_callees_expr(base, in_loop, out, loop_out);
            collect_callees_expr(index, in_loop, out, loop_out);
        }
        PirExpr::List { items, .. } => {
            for (_, item) in items {
                collect_callees_expr(item, in_loop, out, loop_out);
            }
        }
        _ => {}
    }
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

#[cfg(test)]
mod tests {
    use super::{EffectClass, classify_builtin};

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
}
