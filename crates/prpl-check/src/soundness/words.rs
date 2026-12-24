//! Classify source words using declared domains before normal operator checking.
use super::{LocalBindings, SoundTy, SoundnessCtx};
use prpl_syntax::ast::{Expr, Program};
use prpl_syntax::word_or::Boundary;
use prpl_syntax::{AstVisitor, Span, walk_program};
use std::borrow::Cow;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Plan {
    // The operator is shared across argument clones during pipeline checking.
    // Identity distinguishes equal file-local ranges in a linked program.
    logical: BTreeSet<*const Boundary>,
    inventory: Vec<Occurrence>,
}

/// One default operator in the source and its declared left domain.
#[derive(Clone, Debug)]
pub struct Occurrence {
    /// UTF-8 byte range of the operator.
    pub span: Span,
    /// Original source line.
    pub line: usize,
    /// The domain before flow-sensitive refinement.
    pub domain: &'static str,
}

struct Defaults(bool);
impl AstVisitor for Defaults {
    fn visit_expr(&mut self, expr: &Expr) {
        if matches!(
            expr,
            Expr::Or {
                boundary: Some(_),
                ..
            }
        ) {
            self.0 = true;
        } else if !self.0 {
            prpl_syntax::walk_expr(self, expr);
        }
    }
}

fn plan(program: &Program, file: &str) -> Plan {
    let mut ctx = SoundnessCtx::new(program, file);
    ctx.words = Some(Plan::default());
    ctx.run(program);
    ctx.words.unwrap_or_default()
}

/// Report operator positions for compatibility replays without evaluating user code.
pub fn inventory(program: &Program, file: &str) -> Vec<Occurrence> {
    let mut items = plan(program, file).inventory;
    items.sort_by_key(|item| item.span.start);
    items.dedup_by_key(|item| item.span.start);
    items
}

/// Produce the same AST as symbolic disjunction for plain Boolean operands.
pub fn resolve<'a>(program: &'a Program, file: &str) -> Cow<'a, Program> {
    let mut defaults = Defaults(false);
    walk_program(&mut defaults, program);
    if !defaults.0 {
        return Cow::Borrowed(program);
    }
    let choices = plan(program, file);
    if choices.logical.is_empty() {
        return Cow::Borrowed(program);
    }
    let mut result = program.clone();
    prpl_syntax::word_or::lower(
        &mut result,
        |expr| matches!(expr, Expr::Or {boundary:Some(word),..} if choices.logical.contains(&std::sync::Arc::as_ptr(word))),
    );
    Cow::Owned(result)
}

pub(super) fn invalid_logic(op: prpl_syntax::ast::BinOp, left: &SoundTy, right: &SoundTy) -> bool {
    op == prpl_syntax::ast::BinOp::Or && (!boolean_operand(left) || !boolean_operand(right))
}

fn boolean_operand(ty: &SoundTy) -> bool {
    matches!(ty, SoundTy::Bool | SoundTy::BoolValue(_) | SoundTy::Unknown)
}

impl SoundnessCtx<'_> {
    pub(super) fn classify_word(
        &mut self,
        left: &Expr,
        ty: &SoundTy,
        word: &Boundary,
        line: usize,
        env: &LocalBindings,
    ) {
        let span = word.span;
        let domain = match ty {
            SoundTy::Result(..) => "result",
            SoundTy::Optional(_) => "optional",
            _ if matches!(left, Expr::Ident {name, ..} if env.recovery.contains(name)) => {
                "recovery"
            }
            SoundTy::Bool | SoundTy::BoolValue(_) => "bool",
            SoundTy::Generic(_) => {
                self.diags
                    .push(prpl_diag::expressions::ambiguous_or(self.file, line, span));
                "generic"
            }
            SoundTy::Unknown => "unknown",
            _ => "other",
        };
        if let Some(plan) = &mut self.words {
            if domain == "bool" {
                plan.logical.insert(std::ptr::from_ref(word));
            }
            plan.inventory.push(Occurrence { span, line, domain });
        }
    }
}
