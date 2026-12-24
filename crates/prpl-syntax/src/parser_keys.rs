//! Canonical keys, literal types and dictionary signatures.
use crate::ast::{LiteralType, TextIndex, TypeExpr};
use crate::parser::{Parser, unquote_plain};
use crate::token::{Span, SyntaxKind as K};
use prpl_diag::syntax;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Keys(BTreeMap<Option<String>, (usize, Span)>);

impl Keys {
    pub(super) fn insert(
        &mut self,
        parser: &mut Parser<'_>,
        name: Option<String>,
        line: usize,
        span: Span,
    ) {
        if let Some(&(first, original)) = self.0.get(&name) {
            let key = name.as_deref().unwrap_or("[k: text]");
            parser.diags.push(syntax::duplicate_key(
                parser.file,
                first,
                original,
                key,
                line,
            ));
            parser
                .diags
                .push(syntax::duplicate_key(parser.file, line, span, key, first));
        } else {
            self.0.insert(name, (line, span));
        }
    }
}

impl Parser<'_> {
    fn through_previous(&self, mut span: Span) -> Span {
        if let Some(token) = self.tokens.get(self.pos.saturating_sub(1)) {
            span.end = span.end.max(token.span.end);
        }
        span
    }

    fn static_text(&mut self) -> String {
        if !matches!(self.cur().kind, K::StringLit | K::RawStringLit) {
            self.diags.push(syntax::static_text(
                self.file,
                self.cur().line,
                self.cur().span,
            ));
            return String::new();
        }
        let token = self.bump();
        let mut chars = token.text.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                chars.next();
            } else if ch == '{' {
                self.diags
                    .push(syntax::static_text(self.file, token.line, token.span));
                break;
            }
        }
        unquote_plain(&token.text)
    }

    pub(super) fn literal_type(&mut self) -> Option<TypeExpr> {
        let span = self.cur().span;
        let literal = match self.cur().kind {
            K::StringLit | K::RawStringLit => LiteralType::Text(self.static_text()),
            K::KwTrue | K::KwFalse => LiteralType::Bool(self.bump().kind == K::KwTrue),
            K::Minus if self.peek_kind(1) != K::IntLit => return None,
            K::IntLit | K::Minus => {
                let negative = self.eat(K::Minus);
                let token = self.bump();
                let value = prpl_constants::integer::endpoint(&token.text, negative)
                    .unwrap_or_else(|| {
                        self.diags.push(prpl_diag::range::integer_literal_overflow(
                            self.file, token.line,
                        ));
                        0
                    });
                LiteralType::Int(value)
            }
            _ => return None,
        };
        Some(TypeExpr::Literal(literal, self.through_previous(span)))
    }

    pub(super) fn starts_index(&self) -> bool {
        self.at(K::LBracket) && self.peek_kind(1) == K::Ident && self.peek_kind(2) == K::Colon
    }

    pub(super) fn text_index(&mut self) -> TextIndex {
        let open = self.bump();
        let binder = self.bump().text;
        self.bump();
        if self.at(K::Ident) && self.cur().text == "text" {
            self.bump();
        } else {
            self.diags.push(syntax::index_domain(
                self.file,
                self.cur().line,
                self.cur().span,
            ));
        }
        self.expect(K::RBracket, "']'");
        let span = self.through_previous(open.span);
        self.expect(K::Colon, "':'");
        TextIndex {
            readonly: false,
            binder,
            span,
            line: open.line,
            value: self.parse_type_expr(),
        }
    }

    pub(super) fn field_key(&mut self) -> (String, Span) {
        let span = self.cur().span;
        let name = match self.cur().kind {
            K::StringLit | K::RawStringLit => self.static_text(),
            K::LBracket => {
                self.bump();
                let mut key = self.static_text();
                while self.eat(K::Plus) {
                    key.push_str(&self.static_text());
                }
                self.expect(K::RBracket, "']'");
                key
            }
            _ => self.expect_field_name(),
        };
        (name, self.through_previous(span))
    }
}
