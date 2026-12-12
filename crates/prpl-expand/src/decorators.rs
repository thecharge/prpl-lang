//! Step-bounded and memory-bounded capability-free compile-time `@decorator`
//! evaluator (`S-DEC-4..7`, `E021`).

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
    let mut state = ExpandState {
        budget,
        file,
        expanded_count: 0,
        steps_used: 0,
        nodes_added: 0,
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

    DecoratorExpandResult {
        program: Program { items: out_items },
        expanded_count: state.expanded_count,
        steps_used: state.steps_used,
        diags: state.diags,
    }
}

struct ExpandState<'a> {
    budget: DecoratorBudget,
    file: &'a str,
    expanded_count: usize,
    steps_used: usize,
    nodes_added: usize,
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
                self.diags.push(Diagnostic::error(
                    "E019",
                    self.file,
                    dec.line,
                    format!("@decorator '{}' cannot use @{}", fd.name, dec.name),
                    "Compile-time decorators cannot override security or quality invariants.",
                    "Remove this escape-hatch decorator from the @decorator definition.",
                ));
            }
        }
        for p in &fd.params {
            if p.is_mut {
                self.diags.push(Diagnostic::error(
                    "E018",
                    self.file,
                    fd.line,
                    format!("@decorator '{}' cannot take mutable parameter", fd.name),
                    "Compile-time decorators run in a pure, capability-free sandbox.",
                    "Remove 'mut' from the decorator parameter.",
                ));
            }
        }
        let mut checker = DecoratorSandboxChecker {
            file: self.file,
            fn_name: &fd.name,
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
                self.diags.push(Diagnostic::error(
                    "E017",
                    self.file,
                    dec.line,
                    "compile-time decorator step limit exceeded",
                    "Decorators run in a bounded compile-time sandbox.",
                    "Simplify the decorator or reduce compile-time iterations.",
                ));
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
        match dec.name.as_str() {
            "retry" => {
                if !has_idempotent {
                    self.diags.push(Diagnostic::error(
                        "E021",
                        self.file,
                        dec.line,
                        format!("@retry on '{}' requires @idempotent", out.name),
                        "Only idempotent functions can be wrapped with @retry.",
                        "Add @idempotent above the function declaration.",
                    ));
                    return true;
                }
                let attempts = extract_int_arg(&dec.args).unwrap_or(3);
                if attempts <= 0
                    || usize::try_from(attempts).unwrap_or(usize::MAX) > self.budget.max_nodes
                {
                    self.diags.push(Diagnostic::error(
                        "E017",
                        self.file,
                        dec.line,
                        "compile-time @retry attempt count exceeds sandbox limit",
                        "Compile-time decorator expansion enforces bounded memory.",
                        "Use a small positive integer retry count.",
                    ));
                    return true;
                }
                if self.charge_node(dec.line) {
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
            self.diags.push(Diagnostic::error(
                "E017",
                self.file,
                line,
                "compile-time decorator memory limit exceeded",
                "Too many AST nodes synthesized during decorator expansion.",
                "Reduce decorator expansion size.",
            ));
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
    let loop_stmt = Stmt::Expr {
        expr: Expr::For {
            kind: ForKind::Each {
                pat: Pattern::Ident("__prpl_attempt".to_owned()),
                iter: Box::new(Expr::Range {
                    start: Box::new(Expr::Int {
                        value: 0,
                        unit: None,
                        line,
                    }),
                    end: Box::new(Expr::Int {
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
    };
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

struct DecoratorSandboxChecker<'a> {
    file: &'a str,
    fn_name: &'a str,
    diags: &'a mut Vec<Diagnostic>,
}

impl AstVisitor for DecoratorSandboxChecker<'_> {
    fn visit_stmt(&mut self, stmt: &Stmt) {
        if let Stmt::Let {
            is_mut: true, line, ..
        } = stmt
        {
            self.diags.push(Diagnostic::error(
                "E018",
                self.file,
                *line,
                format!(
                    "@decorator '{}' cannot declare mutable variable",
                    self.fn_name
                ),
                "Compile-time decorators execute in a pure, capability-free sandbox.",
                "Use immutable bindings inside @decorator bodies.",
            ));
        }
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Call { callee, line, .. } = expr
            && let Some(name) = decorator_callee_name(callee)
            && is_forbidden_decorator_io(&name)
        {
            self.diags.push(Diagnostic::error(
                "E015",
                self.file,
                *line,
                format!("@decorator '{}' cannot call '{name}'", self.fn_name),
                "Compile-time decorators run in a capability-free sandbox with zero I/O.",
                "Move I/O into the wrapped function or keep the decorator pure.",
            ));
        }
        walk_expr(self, expr);
    }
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
            | "write_csv"
            | "env"
            | "sleep"
            | "spawn"
    ) || name.starts_with("http.")
        || name.starts_with("db.")
        || name.starts_with("fs.")
        || name.starts_with("os.")
        || name.starts_with("gpu.")
        || name == "regex.search_file"
        || name == "open"
        || name == "create"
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
        let src = r#"
@decorator
@allow_unsafe("bad")
fn evil_dec(mut f: fn(int): int): fn(int): int {
    let mut c = 0
    let _ = env("SECRET")
    return f
}
"#;
        let parsed = prpl_syntax::parse(src, "dec.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let res = expand_decorators(&parsed.program, DecoratorBudget::default(), "dec.prpl");
        let codes: Vec<&str> = res.diags.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"E019"), "expected E019, got {codes:?}");
        assert!(codes.contains(&"E018"), "expected E018, got {codes:?}");
        assert!(codes.contains(&"E015"), "expected E015, got {codes:?}");
    }
}
