//! Preserve grouping until the checker knows which word defaults are Boolean.
use crate::ast::{BinOp, Expr, OrAction, Program, TypeExpr};
use crate::mapped::annotations::Annotations;
use crate::parser::Parser;
use crate::token::{Span, SyntaxKind as K};
use serde::{Deserialize, Serialize};

/// Only operators encountered at this nesting level may be regrouped.
/// Parsing a parenthesized expression starts a fresh boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Shape {
    pipes: usize,
    ternaries: usize,
    tail_pipe: bool,
}

/// Original word range and the lower-precedence structure on either side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Boundary {
    /// Half-open UTF-8 byte range of the operator.
    pub span: Span,
    left: Shape,
    right: Shape,
}

impl Parser<'_> {
    pub(super) fn parse_or_expr(&mut self) -> Expr {
        let (mut left, mut shape) = self.ternary();
        while self.at(K::KwOr) {
            let word = self.bump();
            let mut right = Shape::default();
            let action = self.extend_expr(word.line, |p| match p.cur().kind {
                K::KwReturn | K::KwExit => {
                    let ret = p.bump().kind == K::KwReturn;
                    let arg = (!p.action_end()).then(|| Box::new(p.ternary().0));
                    if ret {
                        OrAction::Return(arg)
                    } else {
                        OrAction::Exit(arg)
                    }
                }
                K::KwSkip => {
                    p.bump();
                    OrAction::Skip
                }
                K::KwStop => {
                    p.bump();
                    OrAction::Stop
                }
                _ => {
                    let (value, edges) = p.ternary();
                    right = edges;
                    OrAction::Default(Box::new(value))
                }
            });
            let default = matches!(action, OrAction::Default(_));
            left = Expr::Or {
                boundary: default.then(|| {
                    std::sync::Arc::new(Boundary {
                        span: word.span,
                        left: shape,
                        right,
                    })
                }),
                left: Box::new(left),
                action,
                line: word.line,
            };
            if !default {
                break;
            }
            shape = right;
        }
        left
    }

    fn ternary(&mut self) -> (Expr, Shape) {
        let (cond, pipes) = self.pipeline();
        let mut shape = Shape {
            pipes,
            ternaries: 0,
            tail_pipe: pipes != 0,
        };
        if !self.at(K::Question) {
            return (cond, shape);
        }
        let line = self.bump().line;
        self.skip_blank_lines();
        let then_expr = self.parse_expr();
        self.skip_blank_lines();
        self.expect(K::Colon, "':'");
        self.skip_blank_lines();
        if !self.enter_depth() {
            self.leave_depth();
            return (cond, shape);
        }
        let (else_expr, tail) = self.extend_expr(line, Self::ternary);
        self.leave_depth();
        shape.ternaries = tail.ternaries + 1;
        shape.tail_pipe = tail.tail_pipe;
        (
            Expr::Ternary {
                cond: Box::new(cond),
                then_expr: Box::new(then_expr),
                else_expr: Box::new(else_expr),
                line,
            },
            shape,
        )
    }

    fn action_end(&self) -> bool {
        matches!(
            self.cur().kind,
            K::Newline | K::RBrace | K::RParen | K::RBracket | K::Comma | K::Eof | K::Semicolon
        )
    }

    fn pipeline(&mut self) -> (Expr, usize) {
        let mut left = self.parse_logic_or();
        let mut pipes = 0;
        loop {
            let saved = self.pos;
            while self.eat(K::Newline) {}
            if !self.at(K::PipeGt) {
                self.pos = saved;
                break;
            }
            let line = self.bump().line;
            pipes += 1;
            left = Expr::Pipe {
                left: Box::new(left),
                right: Box::new(self.extend_expr(line, Self::parse_logic_or)),
                line,
            };
        }
        (left, pipes)
    }
}

/// Convert the selected words to lazy Boolean operators, inside out.
pub fn lower(program: &mut Program, select: impl Fn(&Expr) -> bool) {
    let mut walk = Annotations(
        |_: &mut TypeExpr| {},
        |expr: &mut Expr| {
            if matches!(
                expr,
                Expr::Or {
                    boundary: Some(_),
                    ..
                }
            ) && select(expr)
            {
                let Expr::Or {
                    left,
                    action: OrAction::Default(right),
                    boundary: Some(edges),
                    line,
                } = std::mem::replace(expr, Expr::Null { line: 0 })
                else {
                    unreachable!()
                };
                *expr = join(*left, *right, &edges, line);
            }
        },
    );
    for item in &mut program.items {
        walk.item(item);
    }
}

fn join(mut left: Expr, mut right: Expr, edges: &Boundary, line: usize) -> Expr {
    let mut target = &mut left;
    for _ in 0..edges.left.ternaries {
        let Expr::Ternary { else_expr, .. } = target else {
            break;
        };
        target = else_expr;
    }
    if edges.left.tail_pipe
        && let Expr::Pipe { right, .. } = target
    {
        target = right;
    }
    let mut first = &mut right;
    if edges.right.ternaries != 0
        && let Expr::Ternary { cond, .. } = first
    {
        first = cond;
    }
    for _ in 0..edges.right.pipes {
        let Expr::Pipe { left, .. } = first else {
            break;
        };
        first = left;
    }
    let lhs = std::mem::replace(target, Expr::Null { line });
    let rhs = std::mem::replace(first, Expr::Null { line });
    *first = Expr::Binary {
        op: BinOp::Or,
        left: Box::new(lhs),
        right: Box::new(rhs),
        line,
    };
    *target = right;
    left
}
