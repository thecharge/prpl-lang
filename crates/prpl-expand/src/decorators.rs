//! Step-bounded and memory-bounded capability-free compile-time `@decorator`
//! evaluator (`S-DEC-4..7`, `E021`).

mod http_routes;
mod openapi;
mod retry;
pub use http_routes::lower_http_routes;
pub use retry::lower_retries;

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Block, Decorator, Expr, FnDecl, ForKind, Item, Pattern, Program, Stmt};
use prpl_syntax::{AstVisitor, walk_block, walk_expr, walk_stmt};

/// Resource limits enforced on compile-time decorator evaluation (`S-DEC-5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecoratorBudget {
    /// Maximum evaluation steps permitted per program.
    pub max_steps: usize,
    /// Maximum synthesized AST statements permitted per program.
    pub max_nodes: usize,
}

impl Default for DecoratorBudget {
    fn default() -> Self {
        let cfg = prpl_config::DecoratorBudgetConfig::default();
        Self {
            max_steps: cfg.max_steps,
            max_nodes: cfg.max_nodes,
        }
    }
}

/// Output of compile-time decorator expansion.
#[derive(Debug, Clone)]
pub struct DecoratorExpandResult {
    /// Expanded program with zero residual decorator runtime closures.
    pub program: Program,
    /// Number of decorators expanded.
    pub expanded_count: usize,
    /// Total compile-time evaluation steps consumed.
    pub steps_used: usize,
    /// Diagnostics emitted (`E021` or budget exhaustion).
    pub diags: Vec<Diagnostic>,
}

/// Expand compile-time `@decorator` wrappers (e.g. `@retry(n)`, `@trace`) directly into
/// specialized AST with zero runtime closures (`S-DEC-5`, `S-DEC-7`).
pub fn expand_decorators(
    program: &Program,
    budget: DecoratorBudget,
    file: &str,
) -> DecoratorExpandResult {
    let forbidden_aliases = collect_forbidden_io_aliases(program);
    let custom_decorators = collect_custom_decorators(program);
    let mut state = ExpandState {
        budget,
        file,
        forbidden_aliases,
        custom_decorators,
        expanded_count: 0,
        steps_used: 0,
        nodes_added: 0,
        attempts: Vec::new(),
        names: retry::function_names(program),
        diags: Vec::new(),
    };
    let mut out_items = Vec::with_capacity(program.items.len());
    for item in &program.items {
        let expanded = match item {
            Item::FnDecl(fd) => {
                state.validate_decorator_sandbox(fd, &[]);
                Item::FnDecl(state.expand_fn(fd, &[]))
            }
            Item::Export {
                decorators,
                item: inner,
                line,
            } => {
                if let Item::FnDecl(fd) = inner.as_ref() {
                    state.validate_decorator_sandbox(fd, decorators);
                    let next_fn = state.expand_fn(fd, decorators);
                    Item::Export {
                        decorators: Vec::new(),
                        item: Box::new(Item::FnDecl(next_fn)),
                        line: *line,
                    }
                } else {
                    item.clone()
                }
            }
            other => other.clone(),
        };
        out_items.push(expanded);
    }

    out_items.extend(state.attempts);
    let expanded_prog = Program { items: out_items };
    let final_prog = http_routes::lower_http_routes(&expanded_prog).into_owned();
    DecoratorExpandResult {
        program: final_prog,
        expanded_count: state.expanded_count,
        steps_used: state.steps_used,
        diags: state.diags,
    }
}

struct ExpandState<'a> {
    budget: DecoratorBudget,
    file: &'a str,
    forbidden_aliases: std::collections::BTreeSet<String>,
    custom_decorators: std::collections::BTreeSet<String>,
    expanded_count: usize,
    steps_used: usize,
    nodes_added: usize,
    attempts: Vec<Item>,
    names: std::collections::BTreeSet<String>,
    diags: Vec<Diagnostic>,
}

impl ExpandState<'_> {
    fn validate_decorator_sandbox(&mut self, fd: &FnDecl, outer_decs: &[Decorator]) {
        let is_decorator = outer_decs
            .iter()
            .chain(&fd.decorators)
            .any(|d| d.name == "decorator");
        if !is_decorator {
            return;
        }
        for dec in outer_decs.iter().chain(&fd.decorators) {
            if matches!(
                dec.name.as_str(),
                "allow_unsafe" | "allow_mutation" | "ignore_metric"
            ) {
                self.diags.push(prpl_diag::expansion::decorator_nesting(
                    self.file, dec.line, &fd.name, &dec.name,
                ));
            }
        }
        for p in &fd.params {
            if p.is_mut {
                self.diags.push(prpl_diag::expansion::mutable_parameter(
                    self.file, fd.line, &fd.name,
                ));
            }
        }
        let mut checker = DecoratorSandboxChecker {
            file: self.file,
            fn_name: &fd.name,
            forbidden_aliases: &self.forbidden_aliases,
            in_lambda: false,
            diags: &mut self.diags,
        };
        walk_block(&mut checker, &fd.body);
    }

    fn expand_fn(&mut self, fd: &FnDecl, outer_decs: &[Decorator]) -> FnDecl {
        let mut out = fd.clone();
        let all_decs: Vec<Decorator> = outer_decs.iter().chain(&fd.decorators).cloned().collect();
        let has_idempotent = all_decs.iter().any(|d| d.name == "idempotent");
        let mut remaining = Vec::new();

        for dec in all_decs {
            self.steps_used += 1;
            if self.steps_used > self.budget.max_steps {
                self.diags
                    .push(prpl_diag::expansion::decorator_steps(self.file, dec.line));
                break;
            }
            if !self.apply_decorator(&dec, has_idempotent, &mut out) {
                remaining.push(dec);
            }
        }
        out.decorators = remaining;
        out
    }

    fn apply_decorator(&mut self, dec: &Decorator, has_idempotent: bool, out: &mut FnDecl) -> bool {
        if self.custom_decorators.contains(dec.name.as_str()) {
            return false;
        }
        match dec.name.as_str() {
            "retry" => {
                if !has_idempotent {
                    self.diags.push(prpl_diag::expansion::retry_idempotence(
                        self.file, dec.line, &out.name,
                    ));
                    return true;
                }
                let attempts = extract_int_arg(&dec.args).unwrap_or(3);
                if attempts <= 0
                    || usize::try_from(attempts).unwrap_or(usize::MAX) > self.budget.max_nodes
                {
                    self.diags
                        .push(prpl_diag::expansion::retry_limit(self.file, dec.line));
                    return true;
                }
                if self.charge_node(dec.line) {
                    if out.ret.as_ref().is_some_and(|ret| ret.err_ty.is_some()) {
                        let attempt =
                            retry::split_attempt(out, attempts, dec.line, &mut self.names);
                        self.attempts.push(Item::FnDecl(attempt));
                        self.expanded_count += 1;
                        return true;
                    }
                    let prev = std::mem::replace(
                        &mut out.body,
                        Block {
                            stmts: Vec::new(),
                            line: dec.line,
                            end_line: dec.line,
                        },
                    );
                    out.body = wrap_in_retry_loop(prev, attempts, dec.line);
                    self.expanded_count += 1;
                }
                true
            }
            "trace" => {
                if self.charge_node(dec.line) {
                    out.body
                        .stmts
                        .insert(0, make_trace_stmt(&out.name, dec.line));
                    self.expanded_count += 1;
                }
                true
            }
            _ => false,
        }
    }

    fn charge_node(&mut self, line: usize) -> bool {
        self.nodes_added += 1;
        if self.nodes_added > self.budget.max_nodes {
            self.diags
                .push(prpl_diag::expansion::decorator_memory(self.file, line));
            false
        } else {
            true
        }
    }
}

fn make_trace_stmt(fn_name: &str, line: usize) -> Stmt {
    Stmt::Expr {
        expr: Expr::Call {
            callee: Box::new(Expr::Ident {
                mut_arg: false,
                span: None,
                name: "print".to_owned(),
                line,
            }),
            args: vec![(
                false,
                Expr::Str {
                    parts: vec![prpl_syntax::ast::StrPart::Literal(format!(
                        "enter {fn_name}"
                    ))],
                    multiline: false,
                    line,
                },
            )],
            line,
        },
        line,
    }
}

fn wrap_in_retry_loop(mut body: Block, attempts: i64, line: usize) -> Block {
    let end_line = body.end_line;
    let ends_with_return = body
        .stmts
        .last()
        .is_some_and(|s| matches!(s, Stmt::Return { .. }));
    let final_attempt = if ends_with_return {
        Some(body.stmts.clone())
    } else {
        None
    };
    let terminates = body
        .stmts
        .last()
        .is_some_and(|s| matches!(s, Stmt::Return { .. } | Stmt::Stop { .. }));
    if !terminates {
        body.stmts.push(Stmt::Stop { line: end_line });
    }
    let loop_iters = if ends_with_return {
        (attempts - 1).max(0)
    } else {
        attempts
    };
    let loop_stmt = retry_for(body, loop_iters, line);
    let mut stmts = vec![loop_stmt];
    if let Some(tail) = final_attempt {
        stmts.extend(tail);
    }
    Block {
        stmts,
        line,
        end_line,
    }
}

fn retry_for(body: Block, loop_iters: i64, line: usize) -> Stmt {
    Stmt::Expr {
        expr: Expr::For {
            kind: ForKind::Each {
                pat: Pattern::Ident("_".to_owned()),
                iter: Box::new(Expr::Range {
                    start: Box::new(Expr::Int {
                        unsigned_pattern: false,
                        value: 0,
                        unit: None,
                        line,
                    }),
                    end: Box::new(Expr::Int {
                        unsigned_pattern: false,
                        value: loop_iters,
                        unit: None,
                        line,
                    }),
                    inclusive: false,
                    line,
                }),
                cap: None,
            },
            body,
            line,
        },
        line,
    }
}

struct DecoratorSandboxChecker<'a> {
    file: &'a str,
    fn_name: &'a str,
    forbidden_aliases: &'a std::collections::BTreeSet<String>,
    in_lambda: bool,
    diags: &'a mut Vec<Diagnostic>,
}

impl AstVisitor for DecoratorSandboxChecker<'_> {
    fn visit_stmt(&mut self, stmt: &Stmt) {
        if !self.in_lambda
            && let Stmt::Let {
                is_mut: true, line, ..
            } = stmt
        {
            self.diags.push(prpl_diag::expansion::mutable_variable(
                self.file,
                *line,
                self.fn_name,
            ));
        }
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Lambda { .. } = expr {
            let prev = self.in_lambda;
            self.in_lambda = true;
            walk_expr(self, expr);
            self.in_lambda = prev;
            return;
        }
        if let Expr::Call { callee, line, .. } = expr
            && let Some(name) = decorator_callee_name(callee)
            && (is_forbidden_decorator_io(&name)
                || name
                    .split('.')
                    .next()
                    .is_some_and(|head| self.forbidden_aliases.contains(head)))
        {
            self.diags.push(prpl_diag::expansion::forbidden_call(
                self.file,
                *line,
                self.fn_name,
                &name,
            ));
        }
        walk_expr(self, expr);
    }
}

fn collect_custom_decorators(program: &Program) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    for item in &program.items {
        let (fd, outer) = match item {
            Item::FnDecl(fd) => (fd, &[][..]),
            Item::Export {
                item, decorators, ..
            } => match item.as_ref() {
                Item::FnDecl(fd) => (fd, decorators.as_slice()),
                _ => continue,
            },
            _ => continue,
        };
        if fd
            .decorators
            .iter()
            .chain(outer)
            .any(|d| d.name == "decorator")
        {
            names.insert(fd.name.clone());
        }
    }
    names
}

fn collect_forbidden_io_aliases(program: &Program) -> std::collections::BTreeSet<String> {
    let mut aliases = std::collections::BTreeSet::new();
    for item in &program.items {
        if let Item::Use {
            path,
            alias: Some(alias),
            ..
        } = item
            && matches!(
                path.as_str(),
                "std/fs" | "std/os" | "std/http" | "std/net" | "std/db" | "std/gpu"
            )
        {
            aliases.insert(alias.name.clone());
        }
    }
    aliases
}

fn decorator_callee_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident { name, .. } => Some(name.clone()),
        Expr::Field { value, field, .. } => {
            decorator_callee_name(value).map(|p| format!("{p}.{field}"))
        }
        _ => None,
    }
}

fn is_forbidden_decorator_io(name: &str) -> bool {
    matches!(
        name,
        "read"
            | "write"
            | "read_line"
            | "read_lines"
            | "read_chunks"
            | "read_csv"
            | "read_tsv"
            | "read_psv"
            | "write_csv"
            | "write_psv"
            | "write_tsv"
            | "write_json"
            | "write_jsonl"
            | "open"
            | "create"
            | "close"
            | "env"
            | "sleep"
            | "spawn"
    ) || name.starts_with("http.")
        || name.starts_with("db.")
        || name.starts_with("fs.")
        || name.starts_with("os.")
        || name.starts_with("gpu.")
        || name == "regex.search_file"
}

fn extract_int_arg(args: &[Expr]) -> Option<i64> {
    match args.first() {
        Some(Expr::Int { value, .. }) => Some(*value),
        _ => None,
    }
}

#[cfg(test)]
mod sandbox_tests {
    use super::*;

    #[test]
    fn decorator_sandbox_rejects_io_mutation_and_security_hatches() {
        let src = r"
@decorator
@allow_unsafe(`bad`)
fn evil_dec(mut f: fn(int): int): fn(int): int {
    let mut c = 0
    let _ = env(`SECRET`)
    return f
}
";
        let parsed = prpl_syntax::parse(src, "dec.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let res = expand_decorators(&parsed.program, DecoratorBudget::default(), "dec.prpl");
        let codes: Vec<&str> = res.diags.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"E019"), "expected E019, got {codes:?}");
        assert!(codes.contains(&"E018"), "expected E018, got {codes:?}");
        assert!(codes.contains(&"E015"), "expected E015, got {codes:?}");
        assert!(is_forbidden_decorator_io("regex.search_file"));
        assert!(!is_forbidden_decorator_io("regex.match"));

        let alias_src = r"
use `std/fs` as disk
use `std/math` as m
@decorator
fn sneak(f: fn(int): int): fn(int): int {
    let _ = disk.exists(`secret.txt`)
    return f
}
@decorator
fn pure_alias(f: fn(int): int): fn(int): int {
    let _ = m.abs(-1)
    return f
}
";
        let alias_parsed = prpl_syntax::parse(alias_src, "alias.prpl");
        assert!(alias_parsed.diags.is_empty(), "{:?}", alias_parsed.diags);
        let alias_res = expand_decorators(
            &alias_parsed.program,
            DecoratorBudget::default(),
            "alias.prpl",
        );
        assert_eq!(alias_res.diags.len(), 1, "{:?}", alias_res.diags);
        assert_eq!(alias_res.diags[0].code, "E015");

        let retry_src = r"
@idempotent
@retry(2)
fn flaky(x: int): int {
    let y = x + 1
    return y
}
";
        let retry_parsed = prpl_syntax::parse(retry_src, "retry.prpl");
        assert!(retry_parsed.diags.is_empty(), "{:?}", retry_parsed.diags);
        let retry_res = expand_decorators(
            &retry_parsed.program,
            DecoratorBudget::default(),
            "retry.prpl",
        );
        assert!(retry_res.diags.is_empty(), "{:?}", retry_res.diags);
    }
}
