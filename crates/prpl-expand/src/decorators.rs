//! Step-bounded and memory-bounded capability-free compile-time `@decorator`
//! evaluator (`S-DEC-4..7`, `E021`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Block, Decorator, Expr, FnDecl, ForKind, Item, Pattern, Program, Stmt};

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
        Self {
            max_steps: 10_000,
            max_nodes: 4_096,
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
            Item::FnDecl(fd) => Item::FnDecl(state.expand_fn(fd, &[])),
            Item::Export {
                decorators,
                item: inner,
                line,
            } => {
                if let Item::FnDecl(fd) = inner.as_ref() {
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
    let terminates = body
        .stmts
        .last()
        .is_some_and(|s| matches!(s, Stmt::Return { .. } | Stmt::Stop { .. }));
    if !terminates {
        body.stmts.push(Stmt::Stop { line: end_line });
    }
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
                        value: attempts,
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
    Block {
        stmts: vec![loop_stmt],
        line,
        end_line,
    }
}

fn extract_int_arg(args: &[Expr]) -> Option<i64> {
    match args.first() {
        Some(Expr::Int { value, .. }) => Some(*value),
        _ => None,
    }
}
