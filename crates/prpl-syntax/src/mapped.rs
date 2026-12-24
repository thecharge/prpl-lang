//! Mapped record syntax. The binder is local to the remap and the value type.
use crate::ast::TypeExpr;
use crate::parser::{Parser, unquote_plain};
use crate::token::{Span, SyntaxKind as K};
use serde::{Deserialize, Serialize};

pub(crate) mod annotations;
mod resolve;
pub(crate) use resolve::expand;

/// A mapping before resolving its input and any generic arguments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    /// Local key name.
    pub binder: String,
    /// Exact declaration range of the local key.
    pub key_span: Span,
    /// The entire bracketed key expression.
    pub span: Span,
    /// First source line.
    pub line: usize,
    /// Use the fields of the input record instead of the literal domain.
    pub keyof: bool,
    /// Input type or key union.
    pub domain: TypeExpr,
    /// Optional template, interpreted only for finite domains.
    pub remap: Option<String>,
    /// Preserve, add or remove readonly.
    pub readonly: Option<bool>,
    /// Preserve, add or remove optionality.
    pub optional: Option<bool>,
    /// Result type, possibly a projection such as T[k].
    pub value: TypeExpr,
    /// Exact range of the result type.
    pub value_span: Span,
}

impl Parser<'_> {
    pub(super) fn starts_mapping(&self) -> bool {
        let signed = usize::from(matches!(self.cur().kind, K::Plus | K::Minus));
        let modifier = self
            .tokens
            .get(self.pos + signed)
            .is_some_and(|t| t.text == "readonly");
        let offset = signed + usize::from(modifier);
        self.peek_kind(offset) == K::LBracket
            && self.peek_kind(offset + 1) == K::Ident
            && self.peek_kind(offset + 2) == K::KwIn
    }

    fn map_modifier(&mut self, before: bool) -> Option<bool> {
        let sign = match self.cur().kind {
            K::Plus | K::Minus => Some(self.bump().kind == K::Plus),
            _ => None,
        };
        if before && self.cur().text == "readonly" {
            self.bump();
        } else if before || !self.eat(K::Question) {
            if sign.is_some() {
                self.diags.push(prpl_diag::syntax::map_modifier(
                    self.file,
                    self.cur().line,
                    self.cur().span,
                ));
            }
            return None;
        }
        Some(sign.unwrap_or(true))
    }

    fn map_domain(&mut self) -> (bool, TypeExpr) {
        let keyof = self.cur().text == "keyof"
            && !matches!(self.peek_kind(1), K::RBracket | K::KwAs | K::Pipe);
        if keyof {
            self.bump();
        } else if self.cur().text == "some"
            && self
                .tokens
                .get(self.pos + 1)
                .is_some_and(|t| t.text == "text")
        {
            let bad = self.bump();
            self.diags.push(prpl_diag::syntax::indefinite_map(
                self.file, bad.line, bad.span,
            ));
        }
        (keyof, self.parse_type_expr())
    }

    pub(super) fn parse_mapping(&mut self) -> Box<Mapping> {
        self.has_mapping = true;
        let readonly = self.map_modifier(true);
        let open = self.bump();
        let key = self.bump();
        self.bump();
        let (keyof, domain) = self.map_domain();
        let remap = self.eat(K::KwAs).then(|| {
            let text = self.cur().text.clone();
            self.expect(K::StringLit, "a key template");
            unquote_plain(&text)
        });
        let mut span = open.span;
        span.end = self.cur().span.end;
        self.expect(K::RBracket, "']'");
        let optional = self.map_modifier(false);
        self.expect(K::Colon, "':'");
        let mut value_span = self.cur().span;
        let value = self.parse_type_expr();
        value_span.end = self.tokens[self.pos.saturating_sub(1)]
            .span
            .end
            .max(value_span.end);
        Box::new(Mapping {
            binder: key.text,
            key_span: key.span,
            span,
            line: open.line,
            keyof,
            domain,
            remap,
            readonly,
            optional,
            value,
            value_span,
        })
    }
}
