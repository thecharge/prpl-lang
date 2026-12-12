//! Memory-boundary & wait-effect static checker (`E046`, `E047`, `E048`, `E049`,
//! `W002`, `W003`, `S-MEM-14..23`, `S-EXE-3`).

use crate::cluster::ClusterConfig;
use crate::compliance::callee_dotted_name;
use prpl_diag::Diagnostic;
use prpl_pkg::{MemoryContract, check_memory_compatibility};
use prpl_syntax::ast::{
    Block, ElseBranch, Expr, FnDecl, ForKind, Item, LambdaBody, Pattern, Program, Stmt, TypeArg,
    TypeExpr,
};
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
    let mut limit_protected_fns = BTreeSet::new();
    let mut top_unprotected_calls = BTreeSet::new();
    for item in &program.items {
        if let Item::Stmt(s) = item {
            collect_stmt_limit_protection(
                s,
                false,
                &mut limit_protected_fns,
                &mut top_unprotected_calls,
            );
        }
    }
    let mut ctx = MemWalkCtx {
        recursive: &recursive,
        zero_storage,
        file,
        wrapped_pkgs: &mut mem_limit_wrapped_pkgs,
        diags: &mut res.diags,
    };

    for (name, fd) in &fns {
        let protected = limit_protected_fns.contains(name.as_str())
            && !top_unprotected_calls.contains(name.as_str());
        let mut outer_muts = BTreeSet::new();
        ctx.check_block(&fd.body, name, protected, false, &mut outer_muts);
    }

    let mut top_muts = BTreeSet::new();
    for item in &program.items {
        if let Item::Stmt(s) = item {
            ctx.check_stmt(s, "<main>", false, false, &mut top_muts);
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
        _ => {}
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
        _ => {}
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
        _ => false,
    })
}

fn is_direct_wait_builtin(name: &str) -> bool {
    matches!(name, "sleep" | "gpu.run")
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
        fn_name: &str,
        inside_limit: bool,
        inside_loop: bool,
        outer_muts: &mut BTreeSet<String>,
    ) {
        for stmt in &block.stmts {
            self.check_stmt(stmt, fn_name, inside_limit, inside_loop, outer_muts);
        }
    }

    fn check_stmt(
        &mut self,
        stmt: &Stmt,
        fn_name: &str,
        inside_limit: bool,
        inside_loop: bool,
        outer_muts: &mut BTreeSet<String>,
    ) {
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
                    && !inside_loop
                    && let Pattern::Ident(name) = pat
                {
                    outer_muts.insert(name.clone());
                }
                self.check_expr(value, fn_name, inside_limit, inside_loop, outer_muts);
            }
            Stmt::Assign {
                target,
                value,
                line,
                ..
            } => {
                if inside_loop
                    && let Expr::Ident { name, .. } = target
                    && outer_muts.contains(name)
                    && matches!(value, Expr::List { .. })
                {
                    self.diags.push(Diagnostic::warning(
                        "W003",
                        self.file,
                        *line,
                        format!("loop replaces outer mutable container '{name}'"),
                        "Reassigning an outer container in a loop allocates repeatedly.",
                        "Use Ring<T> or Buf<T> for bounded loop accumulation.",
                    ));
                }
                self.check_expr(value, fn_name, inside_limit, inside_loop, outer_muts);
            }
            Stmt::Yield { value, line } => {
                if self.zero_storage && !inside_limit && !inside_loop {
                    self.diags
                        .push(e046(self.file, *line, fn_name, "yield generator"));
                }
                self.check_expr(value, fn_name, inside_limit, inside_loop, outer_muts);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.check_expr(cond, fn_name, inside_limit, inside_loop, outer_muts);
                self.check_block(then_block, fn_name, inside_limit, inside_loop, outer_muts);
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => {
                            self.check_block(b, fn_name, inside_limit, inside_loop, outer_muts);
                        }
                        ElseBranch::ElseIf(inner) => {
                            self.check_stmt(inner, fn_name, inside_limit, inside_loop, outer_muts);
                        }
                    }
                }
            }
            Stmt::Expr { expr, .. }
            | Stmt::Defer { expr, .. }
            | Stmt::Return {
                value: Some(expr), ..
            } => self.check_expr(expr, fn_name, inside_limit, inside_loop, outer_muts),
            _ => {}
        }
    }

    fn check_expr(
        &mut self,
        expr: &Expr,
        fn_name: &str,
        inside_limit: bool,
        inside_loop: bool,
        outer_muts: &mut BTreeSet<String>,
    ) {
        match expr {
            Expr::Call { callee, args, line } => {
                self.check_call(
                    callee,
                    args,
                    *line,
                    fn_name,
                    inside_limit,
                    inside_loop,
                    outer_muts,
                );
            }
            Expr::For { kind, body, line } => {
                if let ForKind::Each { cap: Some(_), .. } = kind
                    && self.zero_storage
                    && !inside_limit
                {
                    self.diags.push(e046(self.file, *line, fn_name, "cap loop"));
                }
                self.check_block(body, fn_name, inside_limit, true, outer_muts);
            }
            Expr::Or { left, .. }
            | Expr::As { expr: left, .. }
            | Expr::Unary { expr: left, .. } => {
                self.check_expr(left, fn_name, inside_limit, inside_loop, outer_muts);
            }
            Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
                self.check_expr(left, fn_name, inside_limit, inside_loop, outer_muts);
                self.check_expr(right, fn_name, inside_limit, inside_loop, outer_muts);
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
        fn_name: &str,
        inside_limit: bool,
        inside_loop: bool,
        outer_muts: &mut BTreeSet<String>,
    ) {
        if let Some(name) = callee_dotted_name(callee) {
            if name == "mem.limit" {
                for (_, a) in args {
                    if let Expr::Lambda {
                        body: prpl_syntax::ast::LambdaBody::Block(b),
                        ..
                    } = a
                    {
                        self.check_block(b, fn_name, true, inside_loop, outer_muts);
                    } else {
                        self.check_expr(a, fn_name, true, inside_loop, outer_muts);
                    }
                }
                return;
            }
            if inside_limit && let Some((pkg, _)) = name.split_once('.') {
                self.wrapped_pkgs.push(pkg.to_owned());
            }
            if self.zero_storage && !inside_limit && self.recursive.contains(&name) {
                self.diags.push(e046(
                    self.file,
                    line,
                    fn_name,
                    &format!("recursive call '{fn_name} -> {name}'"),
                ));
            }
        }
        for (_, a) in args {
            self.check_expr(a, fn_name, inside_limit, inside_loop, outer_muts);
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
        diags.push(Diagnostic::error(
            "E047",
            file,
            line,
            format!("'{name}' requires an explicit type annotation"),
            "Boards and rings need a fixed element type at declaration.",
            "Write let b: Board<T> = ... or let r: Ring<T> = ....",
        ));
    }
    if name == "queue.ring"
        && let Some(TypeExpr::Named { path, args }) = ty
        && path.last().map(String::as_str) == Some("Ring")
        && let Some(TypeArg::Type(elem_ty)) = args.first()
        && !is_fixed_size_ring_elem(elem_ty)
    {
        diags.push(Diagnostic::error(
            "E048",
            file,
            line,
            "Ring<T> element type must be fixed-size",
            "Rings store elements inline without dynamic heap growth.",
            "Use int, float, bool, or a fixed-size record inside Ring<T>.",
        ));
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
    Diagnostic::error(
        "E046",
        file,
        line,
        format!("growable {kind} in '{fn_name}' outside `mem.limit`"),
        "Zero-storage mode requires `mem.limit` around growable work.",
        "Wrap this call or loop inside `mem.limit(14<MB>) { ... }`.",
    )
}

fn collect_stmt_limit_protection(
    stmt: &Stmt,
    inside_limit: bool,
    protected: &mut BTreeSet<String>,
    unprotected: &mut BTreeSet<String>,
) {
    match stmt {
        Stmt::Let { value, .. }
        | Stmt::Expr { expr: value, .. }
        | Stmt::Yield { value, .. }
        | Stmt::Defer { expr: value, .. }
        | Stmt::Return {
            value: Some(value), ..
        } => collect_expr_limit_protection(value, inside_limit, protected, unprotected),
        Stmt::Assign { value, .. } => {
            collect_expr_limit_protection(value, inside_limit, protected, unprotected);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            collect_expr_limit_protection(cond, inside_limit, protected, unprotected);
            for s in &then_block.stmts {
                collect_stmt_limit_protection(s, inside_limit, protected, unprotected);
            }
            if let Some(ElseBranch::Block(b)) = else_branch {
                for s in &b.stmts {
                    collect_stmt_limit_protection(s, inside_limit, protected, unprotected);
                }
            }
        }
        _ => {}
    }
}

fn collect_expr_limit_protection(
    expr: &Expr,
    inside_limit: bool,
    protected: &mut BTreeSet<String>,
    unprotected: &mut BTreeSet<String>,
) {
    match expr {
        Expr::Call { callee, args, .. } => {
            let is_mem_lim = callee_dotted_name(callee).as_deref() == Some("mem.limit");
            if let Expr::Ident { name, .. } = callee.as_ref() {
                if inside_limit {
                    protected.insert(name.clone());
                } else {
                    unprotected.insert(name.clone());
                }
            }
            for (_, a) in args {
                collect_expr_limit_protection(
                    a,
                    inside_limit || is_mem_lim,
                    protected,
                    unprotected,
                );
            }
        }
        Expr::Lambda { body, .. } => match body {
            LambdaBody::Expr(e) => {
                collect_expr_limit_protection(e, inside_limit, protected, unprotected);
            }
            LambdaBody::Block(b) => {
                for s in &b.stmts {
                    collect_stmt_limit_protection(s, inside_limit, protected, unprotected);
                }
            }
        },
        Expr::Or { left, .. } => {
            collect_expr_limit_protection(left, inside_limit, protected, unprotected);
        }
        Expr::Pipe { left, right, .. } | Expr::Binary { left, right, .. } => {
            collect_expr_limit_protection(left, inside_limit, protected, unprotected);
            collect_expr_limit_protection(right, inside_limit, protected, unprotected);
        }
        _ => {}
    }
}
