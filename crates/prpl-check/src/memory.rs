//! Memory-boundary & wait-effect static checker (`E046`, `E047`, `E048`, `E049`,
//! `W002`, `W003`, `S-MEM-14..23`, `S-EXE-3`).

use crate::cluster::ClusterConfig;
use crate::compliance::callee_dotted_name;
use prpl_diag::Diagnostic;
use prpl_pkg::{MemoryContract, check_memory_compatibility};
use prpl_syntax::ast::{
    Block, ElseBranch, Expr, FnDecl, ForKind, Item, Pattern, Program, Stmt, TypeArg, TypeExpr,
};
use prpl_syntax::visitor::{self, AstVisitor};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Suspension coloring inferred by the `S-EXE-3` fixpoint pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitKind {
    /// Never suspends; compiles to native machine stack with zero overhead.
    Sync,
    /// May suspend on I/O, `cap`, `yield`, `board`, `sleep`, or `@stage`; compiles to a state machine.
    MayWait,
}

/// Result of static memory-boundary and wait-effect analysis.
#[derive(Debug, Clone, Default)]
pub struct MemoryCheckResult {
    /// Function suspension coloring (`S-EXE-3`).
    pub wait_effects: BTreeMap<String, WaitKind>,
    /// Diagnostics (`E046`, `E047`, `E048`, `E049`, `W002`, `W003`).
    pub diags: Vec<Diagnostic>,
}

/// Run wait-effect fixpoint (`S-EXE-3`), zero-storage `mem.limit` reachability (`E046`),
/// `Board<T>`/`Ring<T>` typing (`E047`, `E048`), loop container growth (`W003`),
/// and cross-package `[memory]` compatibility (`E049`, `W002`).
pub fn check_memory_boundaries(
    program: &Program,
    cluster: &ClusterConfig,
    dep_contracts: &BTreeMap<String, MemoryContract>,
    file: &str,
) -> MemoryCheckResult {
    let mut res = MemoryCheckResult::default();
    let fns = collect_functions(program);
    let call_graph = build_call_graph(&fns);
    res.wait_effects = compute_wait_effects(&fns, &call_graph);

    let zero_storage = cluster.memory.spill == "none";
    let recursive = find_recursive_functions(&call_graph);
    let mut mem_limit_wrapped_pkgs = Vec::new();
    let limit_protected_fns = protected_functions(program, &fns);
    let mut ctx = MemWalkCtx {
        recursive: &recursive,
        zero_storage,
        file,
        wrapped_pkgs: &mut mem_limit_wrapped_pkgs,
        diags: &mut res.diags,
    };

    for (name, fd) in &fns {
        let protected = limit_protected_fns.contains(name);
        let mut outer_muts = BTreeSet::new();
        let scope = WalkScope {
            fn_name: name,
            inside_limit: protected,
            inside_loop: false,
        };
        ctx.check_block(&fd.body, scope, &mut outer_muts);
    }

    let mut top_muts = BTreeSet::new();
    let main_scope = WalkScope {
        fn_name: "<main>",
        inside_limit: false,
        inside_loop: false,
    };
    for item in &program.items {
        if let Item::Stmt(s) = item {
            ctx.check_stmt(s, main_scope, &mut top_muts);
        }
    }

    // Cross-package [memory] contract compatibility (E049, W002).
    let app_mem = cluster.to_app_memory_config(mem_limit_wrapped_pkgs);
    for (pkg_name, contract) in dep_contracts {
        res.diags.extend(check_memory_compatibility(
            pkg_name, contract, &app_mem, file,
        ));
    }

    res
}

fn collect_functions(program: &Program) -> BTreeMap<String, &FnDecl> {
    let mut out = BTreeMap::new();
    for item in &program.items {
        match item {
            Item::FnDecl(f) => {
                out.insert(f.name.clone(), f);
            }
            Item::Export { item: inner, .. } => {
                if let Item::FnDecl(f) = inner.as_ref() {
                    out.insert(f.name.clone(), f);
                }
            }
            _ => {}
        }
    }
    out
}

fn build_call_graph(fns: &BTreeMap<String, &FnDecl>) -> BTreeMap<String, BTreeSet<String>> {
    let mut graph = BTreeMap::new();
    for (name, fd) in fns {
        let mut callees = BTreeSet::new();
        collect_block_calls(&fd.body, &mut callees);
        graph.insert(name.clone(), callees);
    }
    graph
}

fn collect_block_calls(block: &Block, callees: &mut BTreeSet<String>) {
    for stmt in &block.stmts {
        collect_stmt_calls(stmt, callees);
    }
}

fn collect_stmt_calls(stmt: &Stmt, callees: &mut BTreeSet<String>) {
    match stmt {
        Stmt::Let { value, .. }
        | Stmt::Expr { expr: value, .. }
        | Stmt::Yield { value, .. }
        | Stmt::Defer { expr: value, .. } => collect_expr_calls(value, callees),
        Stmt::Assign { target, value, .. } => {
            collect_expr_calls(target, callees);
            collect_expr_calls(value, callees);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            collect_expr_calls(cond, callees);
            collect_block_calls(then_block, callees);
            if let Some(eb) = else_branch {
                match eb {
                    ElseBranch::Block(b) => collect_block_calls(b, callees),
                    ElseBranch::ElseIf(inner) => collect_stmt_calls(inner, callees),
                }
            }
        }
        Stmt::Return { value: Some(v), .. }
        | Stmt::Exit {
            message: Some(v), ..
        } => {
            collect_expr_calls(v, callees);
        }
        Stmt::Return { value: None, .. }
        | Stmt::Exit { message: None, .. }
        | Stmt::Skip { .. }
        | Stmt::Stop { .. } => {}
    }
}

fn collect_expr_calls(expr: &Expr, callees: &mut BTreeSet<String>) {
    match expr {
        Expr::Call { callee, args, .. } => {
            if let Some(name) = callee_dotted_name(callee) {
                callees.insert(name);
            }
            for (_, a) in args {
                collect_expr_calls(a, callees);
            }
        }
        Expr::For { body, .. } => collect_block_calls(body, callees),
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            collect_expr_calls(left, callees);
            collect_expr_calls(right, callees);
        }
        Expr::Or { left, .. } | Expr::As { expr: left, .. } | Expr::Unary { expr: left, .. } => {
            collect_expr_calls(left, callees);
        }
        Expr::Lambda { body, .. } => match body {
            prpl_syntax::ast::LambdaBody::Expr(e) => collect_expr_calls(e, callees),
            prpl_syntax::ast::LambdaBody::Block(b) => collect_block_calls(b, callees),
        },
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
        | Expr::Ternary { .. }
        | Expr::Range { .. }
        | Expr::Is { .. }
        | Expr::Field { .. }
        | Expr::Index { .. } => {}
    }
}

fn compute_wait_effects(
    fns: &BTreeMap<String, &FnDecl>,
    graph: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, WaitKind> {
    let mut effects: BTreeMap<String, WaitKind> = fns
        .iter()
        .map(|(name, fd)| {
            let direct = fd.decorators.iter().any(|d| d.name == "stage")
                || fd.ret.as_ref().is_some_and(|r| r.is_yield)
                || block_directly_waits(&fd.body);
            (
                name.clone(),
                if direct {
                    WaitKind::MayWait
                } else {
                    WaitKind::Sync
                },
            )
        })
        .collect();

    loop {
        let mut changed = false;
        for (name, callees) in graph {
            if effects.get(name) == Some(&WaitKind::MayWait) {
                continue;
            }
            let waits = callees
                .iter()
                .any(|c| is_direct_wait_builtin(c) || effects.get(c) == Some(&WaitKind::MayWait));
            if waits {
                effects.insert(name.clone(), WaitKind::MayWait);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    effects
}

fn block_directly_waits(block: &Block) -> bool {
    block.stmts.iter().any(|s| match s {
        Stmt::Yield { .. }
        | Stmt::Expr {
            expr:
                Expr::For {
                    kind: ForKind::Each { cap: Some(_), .. },
                    ..
                },
            ..
        } => true,
        Stmt::Expr {
            expr: Expr::For { body, .. },
            ..
        } => block_directly_waits(body),
        Stmt::If {
            then_block,
            else_branch,
            ..
        } => {
            block_directly_waits(then_block)
                || match else_branch {
                    Some(ElseBranch::Block(b)) => block_directly_waits(b),
                    Some(ElseBranch::ElseIf(inner)) => block_directly_waits(&Block {
                        stmts: vec![(**inner).clone()],
                        line: block.line,
                        end_line: block.end_line,
                    }),
                    None => false,
                }
        }
        Stmt::Let { .. }
        | Stmt::Assign { .. }
        | Stmt::Return { .. }
        | Stmt::Defer { .. }
        | Stmt::Exit { .. }
        | Stmt::Skip { .. }
        | Stmt::Stop { .. }
        | Stmt::Expr { .. } => false,
    })
}

fn is_direct_wait_builtin(name: &str) -> bool {
    matches!(name, "sleep" | "gpu.run" | "gpu.dispatch")
        || name.starts_with("http.")
        || name.starts_with("db.")
        || name.starts_with("board.")
}

fn find_recursive_functions(graph: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    let mut rec = BTreeSet::new();
    for start in graph.keys() {
        let mut visited = BTreeSet::new();
        let mut stack: Vec<&str> = graph
            .get(start)
            .into_iter()
            .flat_map(|s| s.iter().map(String::as_str))
            .collect();
        while let Some(cur) = stack.pop() {
            if cur == start {
                rec.insert(start.clone());
                break;
            }
            if visited.insert(cur)
                && let Some(nexts) = graph.get(cur)
            {
                stack.extend(nexts.iter().map(String::as_str));
            }
        }
    }
    rec
}

#[derive(Clone, Copy)]
struct WalkScope<'a> {
    fn_name: &'a str,
    inside_limit: bool,
    inside_loop: bool,
}

impl WalkScope<'_> {
    fn in_loop(self) -> Self {
        Self {
            inside_loop: true,
            ..self
        }
    }

    fn in_limit(self) -> Self {
        Self {
            inside_limit: true,
            ..self
        }
    }
}

struct MemWalkCtx<'a> {
    recursive: &'a BTreeSet<String>,
    zero_storage: bool,
    file: &'a str,
    wrapped_pkgs: &'a mut Vec<String>,
    diags: &'a mut Vec<Diagnostic>,
}

impl MemWalkCtx<'_> {
    fn check_block(
        &mut self,
        block: &Block,
        scope: WalkScope<'_>,
        outer_muts: &mut BTreeSet<String>,
    ) {
        for stmt in &block.stmts {
            self.check_stmt(stmt, scope, outer_muts);
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt, scope: WalkScope<'_>, outer_muts: &mut BTreeSet<String>) {
        match stmt {
            Stmt::Let {
                is_mut,
                pat,
                ty,
                value,
                line,
                ..
            } => {
                check_board_and_ring_decl(ty.as_ref(), value, *line, self.file, self.diags);
                if *is_mut
                    && !scope.inside_loop
                    && let Pattern::Ident(name) = pat
                {
                    outer_muts.insert(name.clone());
                }
                self.check_expr(value, scope, outer_muts);
            }
            Stmt::Assign {
                target,
                value,
                line,
                ..
            } => {
                self.check_container_replacement(target, value, *line, scope, outer_muts);
                self.check_expr(value, scope, outer_muts);
            }
            Stmt::Yield { value, line } => {
                if self.zero_storage && !scope.inside_limit && !scope.inside_loop {
                    self.diags
                        .push(e046(self.file, *line, scope.fn_name, "yield generator"));
                }
                self.check_expr(value, scope, outer_muts);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.check_expr(cond, scope, outer_muts);
                self.check_block(then_block, scope, outer_muts);
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => {
                            self.check_block(b, scope, outer_muts);
                        }
                        ElseBranch::ElseIf(inner) => {
                            self.check_stmt(inner, scope, outer_muts);
                        }
                    }
                }
            }
            Stmt::Expr { expr, .. }
            | Stmt::Defer { expr, .. }
            | Stmt::Return {
                value: Some(expr), ..
            } => self.check_expr(expr, scope, outer_muts),
            Stmt::Return { value: None, .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }

    fn check_container_replacement(
        &mut self,
        target: &Expr,
        value: &Expr,
        line: usize,
        scope: WalkScope<'_>,
        outer_muts: &BTreeSet<String>,
    ) {
        if scope.inside_loop
            && let Expr::Ident { name, .. } = target
            && outer_muts.contains(name)
            && matches!(value, Expr::List { .. } | Expr::Record { .. })
        {
            self.diags.push(prpl_diag::checking::replaced_container(
                self.file, line, name,
            ));
        }
    }

    fn check_expr(&mut self, expr: &Expr, scope: WalkScope<'_>, outer_muts: &mut BTreeSet<String>) {
        match expr {
            Expr::Call { callee, args, line } => {
                self.check_call(callee, args, *line, scope, outer_muts);
            }
            Expr::For { kind, body, line } => {
                if self.zero_storage && !scope.inside_limit {
                    match kind {
                        ForKind::Each { cap: Some(_), .. } => {
                            self.diags
                                .push(e046(self.file, *line, scope.fn_name, "cap loop"));
                        }
                        ForKind::While(_) | ForKind::Forever if block_allocates_heap(body) => {
                            self.diags.push(e046(
                                self.file,
                                *line,
                                scope.fn_name,
                                "unbounded loop",
                            ));
                        }
                        ForKind::Each { .. } | ForKind::While(_) | ForKind::Forever => {}
                    }
                }
                self.check_block(body, scope.in_loop(), outer_muts);
            }
            Expr::Or { left, .. }
            | Expr::As { expr: left, .. }
            | Expr::Unary { expr: left, .. } => {
                self.check_expr(left, scope, outer_muts);
            }
            Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
                self.check_expr(left, scope, outer_muts);
                self.check_expr(right, scope, outer_muts);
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
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::Is { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. } => {}
        }
    }

    fn check_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
        scope: WalkScope<'_>,
        outer_muts: &mut BTreeSet<String>,
    ) {
        if let Some(name) = callee_dotted_name(callee) {
            if name == "mem.limit" {
                for (index, (_, a)) in args.iter().enumerate() {
                    let limit_scope = if index == 1 && matches!(a, Expr::Lambda { .. }) {
                        scope.in_limit()
                    } else {
                        scope
                    };
                    if let Expr::Lambda {
                        body: prpl_syntax::ast::LambdaBody::Block(b),
                        ..
                    } = a
                    {
                        self.check_block(b, limit_scope, outer_muts);
                    } else {
                        self.check_expr(a, limit_scope, outer_muts);
                    }
                }
                return;
            }
            if scope.inside_limit
                && let Some((pkg, _)) = name.split_once('.')
            {
                self.wrapped_pkgs.push(pkg.to_owned());
            }
            if self.zero_storage && !scope.inside_limit && self.recursive.contains(&name) {
                self.diags.push(e046(
                    self.file,
                    line,
                    scope.fn_name,
                    &format!("recursive call '{} -> {name}'", scope.fn_name),
                ));
            }
        }
        for (_, a) in args {
            self.check_expr(a, scope, outer_muts);
        }
    }
}

fn check_board_and_ring_decl(
    ty: Option<&TypeExpr>,
    value: &Expr,
    line: usize,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let call_name = match value {
        Expr::Call { callee, .. } => callee_dotted_name(callee),
        Expr::Or { left, .. } => match left.as_ref() {
            Expr::Call { callee, .. } => callee_dotted_name(callee),
            _ => None,
        },
        _ => None,
    };
    let Some(name) = call_name else {
        return;
    };
    if matches!(name.as_str(), "board.open" | "queue.ring") && ty.is_none() {
        diags.push(prpl_diag::checking::annotation_required(file, line, &name));
    }
    if name == "queue.ring"
        && let Some(TypeExpr::Named { path, args }) = ty
        && path.last().map(String::as_str) == Some("Ring")
        && let Some(TypeArg::Type(elem_ty)) = args.first()
        && !is_fixed_size_ring_elem(elem_ty)
    {
        diags.push(prpl_diag::checking::ring_element_size(file, line));
    }
}

fn is_fixed_size_ring_elem(ty: &TypeExpr) -> bool {
    match ty {
        TypeExpr::Named { path, .. } => {
            let name = path.last().map_or("", String::as_str);
            !matches!(name, "text" | "Data" | "Map" | "Set" | "Buf" | "ByteBuf")
        }
        TypeExpr::List(_) => false,
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => {
            is_fixed_size_ring_elem(base)
        }
        TypeExpr::Record(fields) => fields.iter().all(|f| is_fixed_size_ring_elem(&f.ty)),
        _ => true,
    }
}

fn e046(file: &str, line: usize, fn_name: &str, kind: &str) -> Diagnostic {
    prpl_diag::checking::unbounded_container(file, line, kind, fn_name)
}

// A direct call inherits its caller's memory boundary. Only the body of
// mem.limit executes inside the new boundary, never the budget expression.
#[derive(Default)]
struct Calls {
    bounded: BTreeSet<String>,
    inherited: BTreeSet<String>,
    escaped: BTreeSet<String>,
    in_boundary: bool,
}

impl AstVisitor for Calls {
    fn visit_expr(&mut self, expr: &Expr) {
        let Expr::Call { callee, args, .. } = expr else {
            if let Expr::Ident { name, .. } = expr {
                self.escaped.insert(name.clone());
            }
            visitor::walk_expr(self, expr);
            return;
        };
        let limit = callee_dotted_name(callee).as_deref() == Some("mem.limit");
        if let Expr::Ident { name, .. } = callee.as_ref() {
            if self.in_boundary {
                self.bounded.insert(name.clone());
            } else {
                self.inherited.insert(name.clone());
            }
        } else {
            self.visit_expr(callee);
        }
        let outer = self.in_boundary;
        for (index, (_, arg)) in args.iter().enumerate() {
            self.in_boundary = outer || (limit && index == 1 && matches!(arg, Expr::Lambda { .. }));
            self.visit_expr(arg);
        }
        self.in_boundary = outer;
    }
}

fn propagate(seeds: &mut BTreeSet<String>, graph: &BTreeMap<&str, BTreeSet<String>>) {
    let mut queue: Vec<_> = seeds.iter().cloned().collect();
    while let Some(caller) = queue.pop() {
        if let Some(children) = graph.get(caller.as_str()) {
            for name in children {
                if seeds.insert(name.clone()) {
                    queue.push(name.clone());
                }
            }
        }
    }
}

fn protected_functions(program: &Program, fns: &BTreeMap<String, &FnDecl>) -> BTreeSet<String> {
    let mut roots = Calls::default();
    roots.inherited.insert("main".to_owned());
    for item in &program.items {
        match item {
            Item::Stmt(_) | Item::TestDecl(_) | Item::ProveDecl(_) => roots.visit_item(item),
            Item::Export { item, .. } => {
                if let Item::FnDecl(fd) = item.as_ref() {
                    roots.inherited.insert(fd.name.clone());
                }
            }
            _ => {}
        }
    }
    let mut graph = BTreeMap::new();
    for (name, fd) in fns {
        let mut calls = Calls::default();
        calls.visit_block(&fd.body);
        if fd
            .decorators
            .iter()
            .any(|d| matches!(d.name.as_str(), "stage" | "route"))
        {
            roots.inherited.insert(name.clone());
        }
        roots.escaped.extend(calls.escaped);
        roots.bounded.extend(calls.bounded);
        graph.insert(name.as_str(), calls.inherited);
    }
    // A second unguarded path invalidates the proof even for mutually recursive functions.
    propagate(&mut roots.bounded, &graph);
    roots.inherited.extend(roots.escaped);
    propagate(&mut roots.inherited, &graph);
    roots.bounded.retain(|name| !roots.inherited.contains(name));
    roots.bounded
}

fn block_allocates_heap(body: &Block) -> bool {
    struct HeapFinder {
        found: bool,
    }
    impl prpl_syntax::visitor::AstVisitor for HeapFinder {
        fn visit_expr(&mut self, expr: &Expr) {
            if self.found {
                return;
            }
            if matches!(expr, Expr::List { .. } | Expr::Record { .. }) {
                self.found = true;
                return;
            }
            prpl_syntax::visitor::walk_expr(self, expr);
        }
        fn visit_stmt(&mut self, stmt: &Stmt) {
            if self.found {
                return;
            }
            if matches!(stmt, Stmt::Yield { .. }) {
                self.found = true;
                return;
            }
            prpl_syntax::visitor::walk_stmt(self, stmt);
        }
    }
    let mut finder = HeapFinder { found: false };
    finder.visit_block(body);
    finder.found
}
