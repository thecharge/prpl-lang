//! Hypergraph-backed static loop memory-leak indexer and recursive `SQLite` CTE gate.
//!
//! Emits 5 zero-heuristic AST hyperedges (`idx:loop`, `idx:call_in_loop`, `idx:fn_alloc`,
//! `idx:fn_call`, `idx:loop_rewind_status`) anchored on `file:<rel>` for automatic
//! incremental unload, and evaluates transitive call-graph reachability via `SQLite` CTE.

use crate::graph::HyperGraph;
use crate::repo_index::GateViolation;
use crate::sqlite_store::SqliteHyperGraph;
use prpl_constants::graph::{
    EDGE_IDX_CALL_IN_LOOP, EDGE_IDX_FN_ALLOC, EDGE_IDX_FN_CALL, EDGE_IDX_LOOP,
    EDGE_IDX_LOOP_REWIND_STATUS,
};
use prpl_syntax::ast::{
    Block, ElseBranch, Expr, FnDecl, ForKind, IndexItem, Item, LambdaBody, OrAction, Program,
    RecordFieldInit, Stmt, StrPart,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

struct FnMeta {
    has_mut_or_dec: bool,
}

struct LoopFrame {
    loop_key: String,
    loop_kind: &'static str,
    line: usize,
    in_mem_limit: bool,
    local_vars: BTreeSet<String>,
    blocker: Option<&'static str>,
    had_return: bool,
    had_outer_non_scalar: bool,
}

struct LeakIndexer<'a> {
    graph: &'a mut HyperGraph,
    rel: &'a str,
    file_key: String,
    local_fns: BTreeMap<String, FnMeta>,
    managed_vars: BTreeSet<String>,
    cur_fn_key: String,
    cur_fn_name: String,
    loop_seq: usize,
    mem_limit_depth: usize,
    loop_stack: Vec<LoopFrame>,
}

/// Index all loops, call-graph edges, heap allocations, and rewindability classifications
/// for a parsed PRPL file into the 3-table hypergraph.
pub(crate) fn index_prpl_loop_leaks(graph: &mut HyperGraph, rel: &str, program: &Program) {
    let mut local_fns = BTreeMap::new();
    for item in &program.items {
        let fd = match item {
            Item::FnDecl(f) => Some(f),
            Item::Export { item, .. } => match item.as_ref() {
                Item::FnDecl(f) => Some(f),
                _ => None,
            },
            _ => None,
        };
        if let Some(f) = fd {
            let has_mut_or_dec = f.params.iter().any(|p| p.is_mut) || !f.decorators.is_empty();
            local_fns.insert(f.name.clone(), FnMeta { has_mut_or_dec });
        }
    }

    let mut indexer = LeakIndexer {
        graph,
        rel,
        file_key: format!("file:{rel}"),
        local_fns,
        managed_vars: BTreeSet::new(),
        cur_fn_key: format!("fn:{rel}::<main>"),
        cur_fn_name: "<main>".to_owned(),
        loop_seq: 0,
        mem_limit_depth: 0,
        loop_stack: Vec::new(),
    };
    for item in &program.items {
        indexer.visit_item(item);
    }
}

impl LeakIndexer<'_> {
    fn visit_item(&mut self, item: &Item) {
        match item {
            Item::Export { item, .. } => self.visit_item(item),
            Item::FnDecl(fd) => self.visit_fn(fd),
            Item::Stmt(stmt) => self.visit_stmt(stmt),
            _ => {}
        }
    }

    fn visit_fn(&mut self, fd: &FnDecl) {
        let prev_key = std::mem::replace(
            &mut self.cur_fn_key,
            format!("fn:{}::{}", self.rel, fd.name),
        );
        let prev_name = std::mem::replace(&mut self.cur_fn_name, fd.name.clone());
        let prev_seq = std::mem::replace(&mut self.loop_seq, 0);
        let prev_managed = self.managed_vars.clone();
        self.visit_block(&fd.body);
        self.managed_vars = prev_managed;
        self.loop_seq = prev_seq;
        self.cur_fn_name = prev_name;
        self.cur_fn_key = prev_key;
    }

    fn visit_block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.visit_stmt(stmt);
        }
    }

    fn visit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { pat, ty, value, .. } => {
                if let prpl_syntax::ast::Pattern::Ident(name) = pat {
                    if let Some(frame) = self.loop_stack.last_mut() {
                        frame.local_vars.insert(name.clone());
                    }
                    if is_managed_binding(ty.as_ref(), value) {
                        self.managed_vars.insert(name.clone());
                    }
                }
                self.visit_expr(value, true);
            }
            Stmt::Assign { target, value, .. } => {
                self.record_assign_effect(target, value);
                self.visit_expr(target, false);
                self.visit_expr(value, false);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.visit_expr(cond, false);
                self.visit_block(then_block);
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => self.visit_block(b),
                        ElseBranch::ElseIf(s) => self.visit_stmt(s),
                    }
                }
            }
            Stmt::Return { value, .. } => {
                for frame in &mut self.loop_stack {
                    frame.had_return = true;
                }
                if let Some(e) = value {
                    self.visit_expr(e, false);
                }
            }
            Stmt::Yield { value, .. } => {
                for frame in &mut self.loop_stack {
                    frame.blocker.get_or_insert("uncollected_yield");
                }
                self.visit_expr(value, false);
            }
            Stmt::Defer { expr, .. }
            | Stmt::Expr { expr, .. }
            | Stmt::Exit {
                message: Some(expr),
                ..
            } => self.visit_expr(expr, false),
            Stmt::Exit { message: None, .. } | Stmt::Skip { .. } | Stmt::Stop { .. } => {}
        }
    }

    fn record_assign_effect(&mut self, target: &Expr, value: &Expr) {
        let Some(frame) = self.loop_stack.last_mut() else {
            return;
        };
        match target {
            Expr::Ident { name, .. } => {
                if !frame.local_vars.contains(name)
                    && !self.managed_vars.contains(name)
                    && !is_scalar_expr(value)
                {
                    frame.had_outer_non_scalar = true;
                    frame.blocker.get_or_insert("outer_container_assign");
                }
            }
            Expr::Index { .. } | Expr::Field { .. } => {
                frame.had_outer_non_scalar = true;
                frame.blocker.get_or_insert("outer_container_assign");
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
    }

    fn visit_expr(&mut self, expr: &Expr, value_pos: bool) {
        match expr {
            Expr::Record { fields, line, .. } => self.visit_record_lit(fields, *line),
            Expr::List { items, line, .. } => {
                self.emit_alloc("list", *line);
                for (_, it) in items {
                    self.visit_expr(it, true);
                }
            }
            Expr::Str { parts, line, .. } => self.visit_str_parts(parts, *line),
            Expr::Lambda { body, line, .. } => self.visit_lambda(body, *line),
            Expr::For { kind, body, line } => {
                if value_pos {
                    self.emit_alloc("list", *line);
                }
                self.visit_for_loop(kind, body, *line);
            }
            Expr::Call { callee, args, line } => self.handle_call(callee, args, *line),
            Expr::Pipe { left, right, line } => {
                self.visit_expr(left, true);
                self.record_callee_edge(right, *line);
                self.visit_expr(right, true);
            }
            other => self.visit_sub_expr(other),
        }
    }

    fn visit_lambda(&mut self, body: &LambdaBody, line: usize) {
        self.emit_alloc("closure", line);
        for frame in &mut self.loop_stack {
            frame.blocker.get_or_insert("closure_or_indirect");
        }
        match body {
            LambdaBody::Expr(e) => self.visit_expr(e, true),
            LambdaBody::Block(b) => self.visit_block(b),
        }
    }

    fn visit_sub_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Binary { left, right, .. } => {
                self.visit_expr(left, true);
                self.visit_expr(right, true);
            }
            Expr::Or { left, action, .. } => {
                self.visit_expr(left, true);
                if let OrAction::Default(e) = action {
                    self.visit_expr(e, true);
                }
            }
            Expr::Unary { expr: inner, .. }
            | Expr::As { expr: inner, .. }
            | Expr::Is { expr: inner, .. }
            | Expr::Field { value: inner, .. } => self.visit_expr(inner, true),
            Expr::Index { value, indices, .. } => {
                self.visit_expr(value, true);
                for idx in indices {
                    if let IndexItem::Single(e) = idx {
                        self.visit_expr(e, true);
                    }
                }
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.visit_expr(cond, true);
                self.visit_expr(then_expr, true);
                self.visit_expr(else_expr, true);
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Range { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
    }

    fn visit_record_lit(&mut self, fields: &[RecordFieldInit], line: usize) {
        self.emit_alloc("record", line);
        for f in fields {
            match f {
                RecordFieldInit::Spread(e) | RecordFieldInit::Field { value: e, .. } => {
                    self.visit_expr(e, true);
                }
            }
        }
    }

    fn visit_str_parts(&mut self, parts: &[StrPart], line: usize) {
        if parts.iter().any(|p| matches!(p, StrPart::Interp(_))) {
            self.emit_alloc("text", line);
        }
        for p in parts {
            if let StrPart::Interp(inner) = p {
                self.visit_expr(inner, true);
            }
        }
    }

    fn visit_for_loop(&mut self, kind: &ForKind, body: &Block, line: usize) {
        self.loop_seq += 1;
        let loop_key = format!(
            "loop:{}::{}::L{}",
            self.rel, self.cur_fn_name, self.loop_seq
        );
        let (loop_kind, cap_blocked) = match kind {
            ForKind::Each { iter, cap, .. } => {
                self.visit_expr(iter, true);
                if cap.is_some() {
                    ("for_each_cap", true)
                } else if matches!(iter.as_ref(), Expr::Range { .. }) {
                    ("for_range", false)
                } else {
                    ("for_each", false)
                }
            }
            ForKind::While(cond) => {
                self.visit_expr(cond, true);
                ("while", false)
            }
            ForKind::Forever => ("forever", false),
        };
        let line_node = format!("line:{line}");
        self.graph.add_edge(
            &[
                EDGE_IDX_LOOP,
                &self.file_key,
                &self.cur_fn_key,
                &loop_key,
                &format!("loop_kind:{loop_kind}"),
                &line_node,
            ],
            1,
            0,
        );
        self.loop_stack.push(LoopFrame {
            loop_key,
            loop_kind,
            line,
            in_mem_limit: self.mem_limit_depth > 0,
            local_vars: BTreeSet::new(),
            blocker: cap_blocked.then_some("for_each_cap"),
            had_return: false,
            had_outer_non_scalar: false,
        });
        self.visit_block(body);
        if let Some(frame) = self.loop_stack.pop() {
            let (status, reason) = if frame.in_mem_limit {
                ("bounded", "mem_limit")
            } else if let Some(b) = frame.blocker {
                ("non_rewindable", b)
            } else if frame.had_return && frame.had_outer_non_scalar {
                ("non_rewindable", "return_with_carried")
            } else {
                ("rewindable", "arena_clean")
            };
            let _ = (frame.loop_kind, frame.line);
            self.graph.add_edge(
                &[
                    EDGE_IDX_LOOP_REWIND_STATUS,
                    &self.file_key,
                    &self.cur_fn_key,
                    &frame.loop_key,
                    &format!("rewind_status:{status}"),
                    &format!("rewind_reason:{reason}"),
                ],
                1,
                0,
            );
        }
    }

    fn handle_call(&mut self, callee: &Expr, args: &[(bool, Expr)], line: usize) {
        self.record_callee_edge(callee, line);
        if let Some(dotted) = extract_dotted_name(callee) {
            if dotted == "mem.limit" {
                self.mem_limit_depth += 1;
                for (_, a) in args {
                    self.visit_expr(a, true);
                }
                self.mem_limit_depth = self.mem_limit_depth.saturating_sub(1);
                return;
            }
            if let Some(kind) = classify_call_alloc(&dotted) {
                self.emit_alloc(kind, line);
            }
            if let Some(meta) = self.local_fns.get(&dotted)
                && meta.has_mut_or_dec
            {
                for frame in &mut self.loop_stack {
                    frame.blocker.get_or_insert("mut_param_call");
                }
            }
            if is_outer_mutating_method(&dotted, &self.managed_vars) {
                for frame in &mut self.loop_stack {
                    frame.blocker.get_or_insert("outer_mutating_method");
                }
            }
        }
        self.visit_expr(callee, true);
        for (_, a) in args {
            self.visit_expr(a, true);
        }
    }

    fn record_callee_edge(&mut self, callee: &Expr, line: usize) {
        let Some(dotted) = extract_dotted_name(callee) else {
            return;
        };
        let target = if self.local_fns.contains_key(&dotted) {
            format!("fn:{}::{dotted}", self.rel)
        } else {
            format!("fn_sym:{dotted}")
        };
        self.graph.add_edge(
            &[EDGE_IDX_FN_CALL, &self.file_key, &self.cur_fn_key, &target],
            1,
            0,
        );
        let line_node = format!("line:{line}");
        for frame in &self.loop_stack {
            self.graph.add_edge(
                &[
                    EDGE_IDX_CALL_IN_LOOP,
                    &self.file_key,
                    &self.cur_fn_key,
                    &frame.loop_key,
                    &target,
                    &line_node,
                ],
                1,
                0,
            );
        }
    }

    fn emit_alloc(&mut self, kind: &str, line: usize) {
        let alloc_node = format!("alloc_kind:{kind}");
        let line_node = format!("line:{line}");
        self.graph.add_edge(
            &[
                EDGE_IDX_FN_ALLOC,
                &self.file_key,
                &self.cur_fn_key,
                &alloc_node,
                &line_node,
            ],
            1,
            0,
        );
        for frame in &self.loop_stack {
            self.graph.add_edge(
                &[
                    EDGE_IDX_FN_ALLOC,
                    &self.file_key,
                    &frame.loop_key,
                    &alloc_node,
                    &line_node,
                ],
                1,
                0,
            );
        }
    }
}

fn is_managed_binding(ty: Option<&prpl_syntax::ast::TypeExpr>, value: &Expr) -> bool {
    if let Some(prpl_syntax::ast::TypeExpr::Named { path, .. }) = ty
        && path
            .last()
            .is_some_and(|n| matches!(n.as_str(), "Ring" | "Buf" | "ByteBuf" | "Board"))
    {
        return true;
    }
    extract_dotted_name(value)
        .is_some_and(|n| matches!(n.as_str(), "queue.ring" | "board.open" | "buf.new"))
}

fn is_scalar_expr(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
    )
}

fn extract_dotted_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident { name, .. } => Some(name.clone()),
        Expr::Field { value, field, .. } => {
            let base = extract_dotted_name(value)?;
            Some(format!("{base}.{field}"))
        }
        _ => None,
    }
}

fn classify_call_alloc(dotted: &str) -> Option<&'static str> {
    if dotted == "clone" || dotted.rsplit_once('.').is_some_and(|(_, m)| m == "clone") {
        return Some("clone");
    }
    if matches!(
        dotted,
        "map.new" | "map.set" | "map.put" | "map.merge" | "set.new" | "set.add"
    ) {
        return Some("map");
    }
    if matches!(
        dotted,
        "text.concat"
            | "text.join"
            | "text.format"
            | "text.replace"
            | "text.slice"
            | "text.split"
            | "json.encode"
    ) {
        return Some("text");
    }
    None
}

fn is_outer_mutating_method(dotted: &str, managed: &BTreeSet<String>) -> bool {
    let Some((recv, method)) = dotted.rsplit_once('.') else {
        return false;
    };
    if matches!(recv, "queue" | "board") || managed.contains(recv) {
        return false;
    }
    matches!(method, "push" | "put" | "set" | "delete" | "pop")
}

const LOOP_LEAK_CTE_SQL: &str = "
WITH RECURSIVE
kind_nodes AS MATERIALIZED (
    SELECT
        (SELECT id FROM nodes WHERE key = ?1) AS k_rewind,
        (SELECT id FROM nodes WHERE key = ?2) AS k_non_rewind,
        (SELECT id FROM nodes WHERE key = ?3) AS k_call_loop,
        (SELECT id FROM nodes WHERE key = ?4) AS k_fn_call,
        (SELECT id FROM nodes WHERE key = ?5) AS k_fn_alloc,
        (SELECT id FROM nodes WHERE key = ?6) AS k_loop
),
non_rewinding_loops(file_nid, fn_nid, loop_nid, reason_nid) AS MATERIALIZED (
    SELECT i1.node_id, i2.node_id, i3.node_id, i5.node_id
    FROM kind_nodes kn
    CROSS JOIN incidence i0 ON i0.node_id = kn.k_rewind AND i0.position = 0
    CROSS JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4 AND i4.node_id = kn.k_non_rewind
    CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
    CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
    CROSS JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
    CROSS JOIN incidence i5 ON i5.edge_id = i0.edge_id AND i5.position = 5
),
loop_seeds(loop_nid, target_nid) AS (
    SELECT loop_nid, loop_nid FROM non_rewinding_loops
    UNION
    SELECT nrl.loop_nid, i4.node_id
    FROM non_rewinding_loops nrl
    CROSS JOIN kind_nodes kn
    CROSS JOIN incidence i3 ON i3.node_id = nrl.loop_nid AND i3.position = 3
    CROSS JOIN incidence i0 ON i0.edge_id = i3.edge_id AND i0.position = 0 AND i0.node_id = kn.k_call_loop
    CROSS JOIN incidence i4 ON i4.edge_id = i3.edge_id AND i4.position = 4
),
loop_reach(loop_nid, target_nid) AS (
    SELECT loop_nid, target_nid FROM loop_seeds
    UNION
    SELECT lr.loop_nid, i3.node_id
    FROM loop_reach lr
    CROSS JOIN kind_nodes kn
    CROSS JOIN incidence i2 ON i2.node_id = lr.target_nid AND i2.position = 2
    CROSS JOIN incidence i0 ON i0.edge_id = i2.edge_id AND i0.position = 0 AND i0.node_id = kn.k_fn_call
    CROSS JOIN incidence i3 ON i3.edge_id = i2.edge_id AND i3.position = 3
)
SELECT DISTINCT
    CAST(n_file.key AS TEXT),
    CAST(n_fn.key AS TEXT),
    CAST(n_kind.key AS TEXT),
    CAST(n_line.key AS TEXT),
    CAST(n_reason.key AS TEXT),
    CAST(n_alloc_owner.key AS TEXT),
    CAST(n_alloc_kind.key AS TEXT)
FROM loop_reach lr
CROSS JOIN kind_nodes kn
CROSS JOIN incidence ia2 ON ia2.node_id = lr.target_nid AND ia2.position = 2
CROSS JOIN incidence ia0 ON ia0.edge_id = ia2.edge_id AND ia0.position = 0 AND ia0.node_id = kn.k_fn_alloc
CROSS JOIN incidence ia3 ON ia3.edge_id = ia2.edge_id AND ia3.position = 3
JOIN non_rewinding_loops nrl ON nrl.loop_nid = lr.loop_nid
CROSS JOIN incidence il3 ON il3.node_id = nrl.loop_nid AND il3.position = 3
CROSS JOIN incidence il0 ON il0.edge_id = il3.edge_id AND il0.position = 0 AND il0.node_id = kn.k_loop
CROSS JOIN incidence il4 ON il4.edge_id = il3.edge_id AND il4.position = 4
CROSS JOIN incidence il5 ON il5.edge_id = il3.edge_id AND il5.position = 5
CROSS JOIN nodes n_file        ON n_file.id = nrl.file_nid
CROSS JOIN nodes n_fn          ON n_fn.id = nrl.fn_nid
CROSS JOIN nodes n_kind        ON n_kind.id = il4.node_id
CROSS JOIN nodes n_line        ON n_line.id = il5.node_id
CROSS JOIN nodes n_reason      ON n_reason.id = nrl.reason_nid
CROSS JOIN nodes n_alloc_owner ON n_alloc_owner.id = lr.target_nid
CROSS JOIN nodes n_alloc_kind  ON n_alloc_kind.id = ia3.node_id
ORDER BY 1, 2, 4, 6, 7";

/// Run the recursive `SQLite` CTE detecting non-rewinding loops that transitively allocate.
pub fn check_loop_memory_leaks(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
) -> io::Result<Vec<GateViolation>> {
    let mut stmt = store
        .conn()
        .prepare(LOOP_LEAK_CTE_SQL)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let rows = stmt
        .query_map(
            rusqlite::params![
                EDGE_IDX_LOOP_REWIND_STATUS.as_bytes(),
                b"rewind_status:non_rewindable".as_slice(),
                EDGE_IDX_CALL_IN_LOOP.as_bytes(),
                EDGE_IDX_FN_CALL.as_bytes(),
                EDGE_IDX_FN_ALLOC.as_bytes(),
                EDGE_IDX_LOOP.as_bytes(),
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            },
        )
        .map_err(|e| io::Error::other(e.to_string()))?;

    let mut violations = Vec::new();
    for row in rows {
        let (file_k, fn_k, kind_k, line_k, reason_k, owner_k, alloc_k) =
            row.map_err(|e| io::Error::other(e.to_string()))?;
        let rel = file_k.strip_prefix("file:").unwrap_or(&file_k);
        if vendors.keys().any(|vp| rel == vp || rel.starts_with(vp)) {
            continue;
        }
        violations.push(GateViolation {
            rule: "loop_transitive_alloc_leak".to_owned(),
            subject: format!("{rel}:{line_k} ({fn_k})"),
            detail: format!(
                "{kind_k} non-rewinding ({reason_k}) transitively allocates {alloc_k} via {owner_k}; wrap in mem.limit or use Ring/Buf"
            ),
        });
    }
    Ok(violations)
}
