//! Type-expression parsing for the PRPL recursive-descent parser.

use crate::ast::{ArrayDim, LimitBound, RecordFieldDecl, TypeArg, TypeExpr};
use crate::parser::Parser;
use crate::parser_keys::Keys;
use crate::token::SyntaxKind;

impl Parser<'_> {
    pub(crate) fn parse_type_expr(&mut self) -> TypeExpr {
        if !self.enter_depth() {
            self.leave_depth();
            return TypeExpr::Named {
                path: vec!["int".to_owned()],
                args: Vec::new(),
            };
        }
        let first = self.parse_type_inter();
        if !self.at(SyntaxKind::Pipe) {
            self.leave_depth();
            return first;
        }
        let mut items = vec![first];
        while self.eat(SyntaxKind::Pipe) && !self.depth_exceeded {
            self.skip_newlines();
            items.push(self.parse_type_inter());
        }
        self.leave_depth();
        TypeExpr::Union(items)
    }

    fn parse_type_inter(&mut self) -> TypeExpr {
        let first = self.parse_type_postfix();
        if !self.at(SyntaxKind::Amp) {
            return first;
        }
        let mut items = vec![first];
        while self.eat(SyntaxKind::Amp) {
            items.push(self.parse_type_postfix());
        }
        TypeExpr::Intersection(items)
    }

    fn parse_type_postfix(&mut self) -> TypeExpr {
        let mut ty = self.parse_type_atom();
        loop {
            if self.at(SyntaxKind::LBracket) {
                ty = self.parse_type_brackets(ty);
            } else if self.eat(SyntaxKind::Question) {
                ty = TypeExpr::Optional(Box::new(ty));
            } else if self.at(SyntaxKind::LParen) {
                ty = self.parse_type_limits(ty);
            } else if self.at(SyntaxKind::Ident)
                && self.cur().text == "check"
                && self.peek_kind(1) == SyntaxKind::LParen
            {
                ty = self.parse_type_check(ty);
            } else {
                break;
            }
        }
        ty
    }

    fn parse_type_brackets(&mut self, base: TypeExpr) -> TypeExpr {
        self.bump();
        if self.eat(SyntaxKind::RBracket) {
            return TypeExpr::List(Box::new(base));
        }
        let mut dims = Vec::new();
        while !self.at(SyntaxKind::RBracket) && !self.at(SyntaxKind::Eof) {
            if self.at(SyntaxKind::IntLit) {
                let token = self.bump();
                let length = prpl_constants::integer::endpoint(&token.text, false)
                    .and_then(|n| usize::try_from(n).ok());
                if let Some(size) = length {
                    dims.push(ArrayDim::Fixed(size));
                } else {
                    self.diags
                        .push(prpl_diag::range::array_extent(self.file, token.line));
                }
            } else {
                dims.push(ArrayDim::Named(self.expect_ident("dimension")));
            }
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
        }
        self.expect(SyntaxKind::RBracket, "']'");
        TypeExpr::Array {
            elem: Box::new(base),
            dims,
        }
    }

    fn parse_type_limits(&mut self, base: TypeExpr) -> TypeExpr {
        self.bump();
        let lo = self.parse_limit_bound();
        self.expect(SyntaxKind::Comma, "','");
        let hi = self.parse_limit_bound();
        let message = if self.eat(SyntaxKind::Comma) {
            Some(self.expect_plain_string("limit message"))
        } else {
            None
        };
        self.expect(SyntaxKind::RParen, "')'");
        TypeExpr::Limits {
            base: Box::new(base),
            lo,
            hi,
            message,
        }
    }

    fn parse_limit_bound(&mut self) -> Option<LimitBound> {
        if self.at(SyntaxKind::Ident) && self.cur().text == "_" {
            self.bump();
            return None;
        }
        let neg = self.eat(SyntaxKind::Minus);
        if self.at(SyntaxKind::IntLit) {
            let value = prpl_constants::integer::endpoint(&self.cur().text, neg);
            if value.is_none() {
                self.diags.push(prpl_diag::range::integer_bound_overflow(
                    self.file,
                    self.cur().line,
                ));
            }
            self.bump();
            return value.map(LimitBound::Int);
        }
        if self.at(SyntaxKind::FloatLit) {
            let raw = self.bump().text.replace('_', "");
            let v = raw.parse::<f64>().unwrap_or(0.0);
            return Some(LimitBound::Float(if neg { -v } else { v }));
        }
        Some(LimitBound::Ident(self.expect_ident("limit bound")))
    }

    fn parse_type_check(&mut self, base: TypeExpr) -> TypeExpr {
        self.bump(); // check
        self.expect(SyntaxKind::LParen, "'('");
        let param = self.expect_ident("check parameter");
        self.expect(SyntaxKind::FatArrow, "'=>'");
        let cond = self.parse_expr();
        self.expect(SyntaxKind::Comma, "','");
        let message = self.expect_plain_string("check message");
        self.expect(SyntaxKind::RParen, "')'");
        TypeExpr::Check {
            base: Box::new(base),
            param,
            cond: Box::new(cond),
            message,
        }
    }

    fn parse_type_atom(&mut self) -> TypeExpr {
        if let Some(ty) = self.literal_type() {
            return ty;
        }
        if self.eat(SyntaxKind::KwFn) {
            self.expect(SyntaxKind::LParen, "'('");
            let mut params = Vec::new();
            while !self.at(SyntaxKind::RParen) && !self.at(SyntaxKind::Eof) {
                params.push(self.parse_type_expr());
                if !self.eat(SyntaxKind::Comma) {
                    break;
                }
            }
            self.expect(SyntaxKind::RParen, "')'");
            let ret = self.parse_opt_ret_type().map(Box::new);
            return TypeExpr::Fn { params, ret };
        }
        if self.at(SyntaxKind::LBrace) {
            return self.parse_record_type();
        }
        if self.eat(SyntaxKind::LParen) {
            let inner = self.parse_type_expr();
            self.expect(SyntaxKind::RParen, "')'");
            return inner;
        }
        let qualifier = self.cur().span;
        let first = if self.at(SyntaxKind::KwNull) {
            self.bump().text
        } else {
            self.expect_ident("type name")
        };
        let mut path = vec![first];
        if self.eat(SyntaxKind::Dot) {
            self.type_qualifiers.push((path[0].clone(), qualifier));
            path.push(self.expect_ident("member type name"));
        }
        let args = self.parse_opt_type_args(path.last().map(String::as_str));
        TypeExpr::Named { path, args }
    }

    fn parse_record_type(&mut self) -> TypeExpr {
        self.bump();
        self.skip_newlines();
        let mut fields = Vec::new();
        let mut parts = Vec::new();
        let mut keys = Keys::default();
        let mut index = None;
        let mut mapping = None;
        while !self.at(SyntaxKind::RBrace) && !self.at(SyntaxKind::Eof) {
            let before = self.pos;
            if self.starts_mapping() {
                mapping = Some(self.parse_mapping());
            } else if self.eat(SyntaxKind::DotDotDot) {
                parts.push(TypeExpr::Record(std::mem::take(&mut fields)));
                parts.push(self.parse_type_expr());
            } else if self.starts_index() {
                let signature = self.text_index();
                keys.insert(self, None, signature.line, signature.span);
                index = Some(Box::new(signature));
            } else {
                let field = self.parse_field_decl();
                keys.insert(
                    self,
                    Some(field.name.clone()),
                    field.key_line,
                    field.key_span,
                );
                fields.push(field);
            }
            self.eat(SyntaxKind::Comma);
            self.skip_newlines();
            if let Some(map) = mapping.take() {
                if !self.at(SyntaxKind::RBrace)
                    || index.is_some()
                    || !fields.is_empty()
                    || !parts.is_empty()
                {
                    self.diags
                        .push(prpl_diag::syntax::mixed_map(self.file, map.line, map.span));
                } else {
                    self.bump();
                    return TypeExpr::Mapped(map);
                }
            }
            if self.pos == before {
                self.bump();
            }
        }
        self.expect(SyntaxKind::RBrace, "'}'");
        let tail = match index {
            Some(index) => TypeExpr::Indexed { fields, index },
            None => TypeExpr::Record(fields),
        };
        if parts.is_empty() {
            return tail;
        }
        parts.push(tail);
        TypeExpr::Intersection(parts)
    }

    fn parse_field_decl(&mut self) -> RecordFieldDecl {
        let key_line = self.cur().line;
        let (name, key_span) = self.field_key();
        let optional = self.eat(SyntaxKind::Question);
        self.expect(SyntaxKind::Colon, "':'");
        let ty = self.parse_type_expr();
        let default = self.eat(SyntaxKind::Eq).then(|| self.parse_expr());
        RecordFieldDecl {
            projected: None,
            key_span,
            key_line,
            name,
            optional,
            ty,
            default,
        }
    }

    fn parse_opt_type_args(&mut self, base_name: Option<&str>) -> Vec<TypeArg> {
        if !self.eat(SyntaxKind::Lt) {
            return Vec::new();
        }
        if matches!(base_name, Some("float" | "f16" | "bf16" | "f32" | "f64")) {
            let unit = self.scan_unit_until_gt();
            return vec![TypeArg::Unit(unit)];
        }
        let mut args = Vec::new();
        self.skip_newlines();
        while !self.at(SyntaxKind::Gt) && !self.at(SyntaxKind::Eof) {
            args.push(self.parse_one_type_arg());
            self.skip_newlines();
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(SyntaxKind::Gt, "'>'");
        args
    }

    fn parse_one_type_arg(&mut self) -> TypeArg {
        if self.at(SyntaxKind::StringLit) || self.at(SyntaxKind::RawStringLit) {
            return TypeArg::Text(self.expect_plain_string("type argument"));
        }
        let neg = self.at(SyntaxKind::Minus);
        if neg || self.at(SyntaxKind::IntLit) || self.at(SyntaxKind::FloatLit) {
            if neg {
                self.bump();
            }
            if self.at(SyntaxKind::FloatLit) {
                let v = self
                    .bump()
                    .text
                    .replace('_', "")
                    .parse::<f64>()
                    .unwrap_or(0.0);
                return TypeArg::Float(if neg { -v } else { v });
            }
            let v = self
                .bump()
                .text
                .replace('_', "")
                .parse::<i64>()
                .unwrap_or(0);
            return TypeArg::Int(if neg { -v } else { v });
        }
        TypeArg::Type(self.parse_type_expr())
    }

    pub(crate) fn scan_unit_until_gt(&mut self) -> String {
        let mut out = String::new();
        while !self.at(SyntaxKind::Gt) && !self.at(SyntaxKind::Eof) && !self.at(SyntaxKind::Newline)
        {
            out.push_str(&self.bump().text);
        }
        self.expect(SyntaxKind::Gt, "'>'");
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn signed_range_endpoints_reject_overflow() {
        use crate::ast::{Item, LimitBound, Stmt, TypeExpr};
        let parsed = crate::parse(
            "let x: int(-9223372036854775808, 0x7fff_ffff_ffff_ffff) = 0",
            "range.prpl",
        );
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        assert!(matches!(
            &parsed.program.items[0],
            Item::Stmt(Stmt::Let {
                ty: Some(TypeExpr::Limits {
                    lo: Some(LimitBound::Int(i64::MIN)),
                    hi: Some(LimitBound::Int(i64::MAX)),
                    ..
                }),
                ..
            })
        ));
        for bound in ["9223372036854775808", "-9223372036854775809"] {
            let parsed = crate::parse(&format!("let x: int({bound}, _) = 0"), "range.prpl");
            assert!(parsed.diags.iter().any(|d| d.code == "E001" && d.line == 1));
        }
    }
}
