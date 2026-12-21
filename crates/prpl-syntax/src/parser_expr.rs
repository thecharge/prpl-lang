//! Expression, pattern, and string-interpolation parsing for PRPL (`S-SYN-8`).

use crate::ast::{
    BinOp, CapSpec, Expr, ForKind, IndexItem, IsTarget, LambdaBody, ListPatItem, OrAction, Pattern,
    RecPatField, RecordFieldInit, StrPart, UnaryOp,
};
use crate::interp_fmt::{decode_escape, interpolation_end, split_interp_format_spec};
use crate::parser::{Parser, parse_source};
use crate::token::SyntaxKind;

impl Parser<'_> {
    pub(crate) fn parse_expr(&mut self) -> Expr {
        let line = self.cur().line;
        if !self.enter_depth() {
            self.leave_depth();
            return Expr::Null { line };
        }
        let res = if self.at(SyntaxKind::KwFor) {
            self.parse_for_expr()
        } else if self.is_lambda_start() {
            self.parse_lambda()
        } else {
            self.parse_or_expr()
        };
        self.leave_depth();
        res
    }

    fn is_lambda_start(&self) -> bool {
        if self.at(SyntaxKind::Ident) && self.peek_kind(1) == SyntaxKind::FatArrow {
            return true;
        }
        if !self.at(SyntaxKind::LParen) {
            return false;
        }
        self.matching_rparen
            .get(self.pos)
            .and_then(|opt| *opt)
            .and_then(|close| self.tokens.get(close + 1))
            .is_some_and(|tok| tok.kind == SyntaxKind::FatArrow)
    }

    fn parse_lambda(&mut self) -> Expr {
        let line = self.cur().line;
        let mut params = Vec::new();
        if self.at(SyntaxKind::Ident) {
            params.push((Pattern::Ident(self.bump().text), None));
        } else {
            self.expect(SyntaxKind::LParen, "'('");
            while !self.at(SyntaxKind::RParen) && !self.at(SyntaxKind::Eof) {
                let pat = self.parse_pattern();
                let ty = if self.eat(SyntaxKind::Colon) {
                    Some(self.parse_type_expr())
                } else {
                    None
                };
                params.push((pat, ty));
                if !self.eat(SyntaxKind::Comma) {
                    break;
                }
            }
            self.expect(SyntaxKind::RParen, "')'");
        }
        self.expect(SyntaxKind::FatArrow, "'=>'");
        let body = if self.at(SyntaxKind::LBrace) {
            LambdaBody::Block(self.parse_block())
        } else {
            LambdaBody::Expr(Box::new(self.parse_expr()))
        };
        Expr::Lambda { params, body, line }
    }

    fn parse_for_expr(&mut self) -> Expr {
        let line = self.bump().line;
        if self.at(SyntaxKind::LBrace) {
            let body = self.parse_block();
            return Expr::For {
                kind: ForKind::Forever,
                body,
                line,
            };
        }
        if self.is_for_in_header() {
            let pat = self.parse_pattern();
            self.expect(SyntaxKind::KwIn, "'in'");
            let iter = self.parse_expr();
            let cap = if self.eat(SyntaxKind::KwCap) {
                if self.at(SyntaxKind::Ident) && self.cur().text == "auto" {
                    self.bump();
                    Some(CapSpec::Auto)
                } else {
                    let raw = self.bump().text.replace('_', "");
                    Some(CapSpec::Fixed(raw.parse::<i64>().unwrap_or(1)))
                }
            } else {
                None
            };
            let body = self.parse_block();
            return Expr::For {
                kind: ForKind::Each {
                    pat,
                    iter: Box::new(iter),
                    cap,
                },
                body,
                line,
            };
        }
        let cond = self.parse_expr();
        let body = self.parse_block();
        Expr::For {
            kind: ForKind::While(Box::new(cond)),
            body,
            line,
        }
    }

    fn is_for_in_header(&self) -> bool {
        let mut depth = 0usize;
        let mut i = 0usize;
        loop {
            match self.peek_kind(i) {
                SyntaxKind::LBrace if depth == 0 => {
                    if i == 0 {
                        depth += 1;
                    } else {
                        return false;
                    }
                }
                SyntaxKind::LBrace | SyntaxKind::LBracket | SyntaxKind::LParen => depth += 1,
                SyntaxKind::RBrace | SyntaxKind::RBracket | SyntaxKind::RParen => {
                    depth = depth.saturating_sub(1);
                }
                SyntaxKind::KwIn if depth == 0 => return true,
                SyntaxKind::Newline | SyntaxKind::Eof => return false,
                _ => {}
            }
            i += 1;
        }
    }

    fn parse_or_expr(&mut self) -> Expr {
        let mut left = self.parse_ternary_expr();
        while self.at(SyntaxKind::KwOr) {
            let line = self.bump().line;
            let action = match self.cur().kind {
                SyntaxKind::KwReturn => {
                    self.bump();
                    if self.is_or_action_end() {
                        OrAction::Return(None)
                    } else {
                        OrAction::Return(Some(Box::new(self.parse_ternary_expr())))
                    }
                }
                SyntaxKind::KwExit => {
                    self.bump();
                    if self.is_or_action_end() {
                        OrAction::Exit(None)
                    } else {
                        OrAction::Exit(Some(Box::new(self.parse_ternary_expr())))
                    }
                }
                SyntaxKind::KwSkip => {
                    self.bump();
                    OrAction::Skip
                }
                SyntaxKind::KwStop => {
                    self.bump();
                    OrAction::Stop
                }
                _ => OrAction::Default(Box::new(self.parse_ternary_expr())),
            };
            let is_terminal = !matches!(action, OrAction::Default(_));
            left = Expr::Or {
                left: Box::new(left),
                action,
                line,
            };
            if is_terminal {
                break;
            }
        }
        left
    }

    fn parse_ternary_expr(&mut self) -> Expr {
        let cond = self.parse_pipe_expr();
        if self.at(SyntaxKind::Question) {
            let line = self.bump().line;
            self.skip_blank_lines();
            let then_expr = self.parse_expr();
            self.skip_blank_lines();
            self.expect(SyntaxKind::Colon, "':'");
            self.skip_blank_lines();
            let else_expr = self.parse_ternary_expr();
            return Expr::Ternary {
                cond: Box::new(cond),
                then_expr: Box::new(then_expr),
                else_expr: Box::new(else_expr),
                line,
            };
        }
        cond
    }

    fn is_or_action_end(&self) -> bool {
        matches!(
            self.cur().kind,
            SyntaxKind::Newline
                | SyntaxKind::RBrace
                | SyntaxKind::RParen
                | SyntaxKind::RBracket
                | SyntaxKind::Comma
                | SyntaxKind::Eof
                | SyntaxKind::Semicolon
        )
    }

    fn parse_pipe_expr(&mut self) -> Expr {
        let mut left = self.parse_logic_or();
        loop {
            let saved = self.pos;
            while self.at(SyntaxKind::Newline) {
                self.bump();
            }
            if self.at(SyntaxKind::PipeGt) {
                let line = self.bump().line;
                let right = self.parse_logic_or();
                left = Expr::Pipe {
                    left: Box::new(left),
                    right: Box::new(right),
                    line,
                };
            } else {
                self.pos = saved;
                break;
            }
        }
        left
    }

    fn parse_logic_or(&mut self) -> Expr {
        let mut left = self.parse_logic_and();
        while self.at(SyntaxKind::PipePipe) {
            let line = self.bump().line;
            self.skip_blank_lines();
            let right = self.parse_logic_and();
            left = Expr::Binary {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
                line,
            };
        }
        left
    }

    fn parse_logic_and(&mut self) -> Expr {
        let mut left = self.parse_equality();
        while self.at(SyntaxKind::AmpAmp) {
            let line = self.bump().line;
            self.skip_blank_lines();
            let right = self.parse_equality();
            left = Expr::Binary {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
                line,
            };
        }
        left
    }

    fn parse_equality(&mut self) -> Expr {
        let left = self.parse_comparison();
        let op = match self.cur().kind {
            SyntaxKind::EqEq => BinOp::Eq,
            SyntaxKind::BangEq => BinOp::Ne,
            _ => return left,
        };
        let line = self.bump().line;
        self.skip_blank_lines();
        let right = self.parse_comparison();
        if matches!(self.cur().kind, SyntaxKind::EqEq | SyntaxKind::BangEq) {
            self.diags.push(prpl_diag::syntax::chained_equality(
                self.file,
                self.cur().line,
            ));
        }
        Expr::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
            line,
        }
    }

    fn parse_comparison(&mut self) -> Expr {
        let left = self.parse_range();
        if self.at(SyntaxKind::KwIs) {
            let line = self.bump().line;
            let target = self.parse_is_target();
            return Expr::Is {
                expr: Box::new(left),
                target,
                line,
            };
        }
        let op = match self.cur().kind {
            SyntaxKind::Lt => BinOp::Lt,
            SyntaxKind::LtEq => BinOp::Le,
            SyntaxKind::Gt => BinOp::Gt,
            SyntaxKind::GtEq => BinOp::Ge,
            _ => return left,
        };
        let line = self.bump().line;
        self.skip_blank_lines();
        let right = self.parse_range();
        if matches!(
            self.cur().kind,
            SyntaxKind::Lt | SyntaxKind::LtEq | SyntaxKind::Gt | SyntaxKind::GtEq
        ) {
            self.diags.push(prpl_diag::syntax::chained_comparison(
                self.file,
                self.cur().line,
            ));
        }
        Expr::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
            line,
        }
    }

    fn parse_is_target(&mut self) -> IsTarget {
        if self.eat(SyntaxKind::KwNull) {
            return IsTarget::Null;
        }
        let mut path = vec![self.expect_ident("type or enum name")];
        if self.eat(SyntaxKind::Dot) {
            path.push(self.expect_ident("enum choice"));
        }
        let mut bindings = Vec::new();
        if self.eat(SyntaxKind::LParen) {
            while !self.at(SyntaxKind::RParen) && !self.at(SyntaxKind::Eof) {
                bindings.push(self.parse_pattern());
                if !self.eat(SyntaxKind::Comma) {
                    break;
                }
            }
            self.expect(SyntaxKind::RParen, "')'");
        }
        IsTarget::Named { path, bindings }
    }

    fn parse_range(&mut self) -> Expr {
        let left = self.parse_cast();
        if (self.at(SyntaxKind::DotDot) || self.at(SyntaxKind::DotDotEq))
            && !matches!(
                self.peek_kind(1),
                SyntaxKind::RBracket | SyntaxKind::Comma | SyntaxKind::Colon | SyntaxKind::Eof
            )
        {
            let inclusive = self.cur().kind == SyntaxKind::DotDotEq;
            let line = self.bump().line;
            let right = self.parse_cast();
            return Expr::Range {
                start: Box::new(left),
                end: Box::new(right),
                inclusive,
                line,
            };
        }
        left
    }

    fn parse_cast(&mut self) -> Expr {
        let left = self.parse_additive();
        if self.at(SyntaxKind::KwAs) {
            let line = self.bump().line;
            let ty = self.parse_type_expr();
            return Expr::As {
                expr: Box::new(left),
                ty,
                line,
            };
        }
        left
    }

    fn parse_additive(&mut self) -> Expr {
        let mut left = self.parse_multiplicative();
        while matches!(self.cur().kind, SyntaxKind::Plus | SyntaxKind::Minus) {
            let op = if self.cur().kind == SyntaxKind::Plus {
                BinOp::Add
            } else {
                BinOp::Sub
            };
            let line = self.bump().line;
            self.skip_blank_lines();
            let right = self.parse_multiplicative();
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                line,
            };
        }
        left
    }

    fn parse_multiplicative(&mut self) -> Expr {
        let mut left = self.parse_unary();
        while matches!(
            self.cur().kind,
            SyntaxKind::Star | SyntaxKind::Slash | SyntaxKind::Percent
        ) {
            let op = match self.cur().kind {
                SyntaxKind::Star => BinOp::Mul,
                SyntaxKind::Slash => BinOp::Div,
                _ => BinOp::Rem,
            };
            let line = self.bump().line;
            self.skip_blank_lines();
            let right = self.parse_unary();
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                line,
            };
        }
        left
    }

    fn parse_unary(&mut self) -> Expr {
        if matches!(self.cur().kind, SyntaxKind::Minus | SyntaxKind::Bang) {
            let op = if self.cur().kind == SyntaxKind::Minus {
                UnaryOp::Neg
            } else {
                UnaryOp::Not
            };
            let line = self.bump().line;
            if matches!(op, UnaryOp::Neg)
                && self.at(SyntaxKind::IntLit)
                && self.peek_kind(1) != SyntaxKind::Caret
                && prpl_constants::integer::endpoint(&self.cur().text, true) == Some(i64::MIN)
                && prpl_constants::integer::Prefix::read(self.cur().text.as_bytes()).is_none()
            {
                let end = self.bump().span.end;
                let unit = self.parse_opt_unit_suffix(end);
                return Expr::Int {
                    value: i64::MIN,
                    unit,
                    line,
                };
            }
            let expr = self.parse_unary();
            return Expr::Unary {
                op,
                expr: Box::new(expr),
                line,
            };
        }
        self.parse_power()
    }

    fn parse_power(&mut self) -> Expr {
        let base = self.parse_postfix();
        if self.at(SyntaxKind::Caret) {
            let line = self.bump().line;
            self.skip_blank_lines();
            let exp = self.parse_unary();
            return Expr::Binary {
                op: BinOp::Pow,
                left: Box::new(base),
                right: Box::new(exp),
                line,
            };
        }
        base
    }

    fn parse_postfix(&mut self) -> Expr {
        let mut expr = self.parse_primary();
        loop {
            if self.at(SyntaxKind::LParen) {
                expr = self.parse_call_suffix(expr);
            } else if self.at(SyntaxKind::LBracket) {
                expr = self.parse_index_suffix(expr);
            } else if self.at(SyntaxKind::Dot) {
                let line = self.bump().line;
                let span = Some(self.cur().span);
                let field = self.expect_field_name();
                expr = Expr::Field {
                    span,
                    value: Box::new(expr),
                    field,
                    line,
                };
            } else {
                break;
            }
        }
        expr
    }

    fn parse_call_suffix(&mut self, callee: Expr) -> Expr {
        let line = self.bump().line;
        self.skip_newlines();
        let mut args = Vec::new();
        while !self.at(SyntaxKind::RParen) && !self.at(SyntaxKind::Eof) {
            let is_spread = self.eat(SyntaxKind::DotDotDot);
            args.push((is_spread, self.parse_expr()));
            self.skip_newlines();
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(SyntaxKind::RParen, "')'");
        let is_mem_limit = matches!(
            &callee,
            Expr::Field { value, field, .. }
                if field == "limit"
                    && matches!(value.as_ref(), Expr::Ident { name, .. } if name == "mem")
        );
        if is_mem_limit && args.len() == 1 && self.at(SyntaxKind::LBrace) {
            let block = self.parse_block();
            args.push((
                false,
                Expr::Lambda {
                    params: Vec::new(),
                    body: LambdaBody::Block(block),
                    line,
                },
            ));
        }
        Expr::Call {
            callee: Box::new(callee),
            args,
            line,
        }
    }

    fn parse_index_suffix(&mut self, value: Expr) -> Expr {
        let line = self.bump().line;
        let mut indices = Vec::new();
        while !self.at(SyntaxKind::RBracket) && !self.at(SyntaxKind::Eof) {
            indices.push(self.parse_index_item());
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
        }
        self.expect(SyntaxKind::RBracket, "']'");
        Expr::Index {
            value: Box::new(value),
            indices,
            line,
        }
    }

    fn parse_opt_slice_end(&mut self) -> Option<Box<Expr>> {
        if matches!(
            self.cur().kind,
            SyntaxKind::Comma | SyntaxKind::RBracket | SyntaxKind::Colon
        ) {
            None
        } else {
            Some(Box::new(self.parse_expr()))
        }
    }

    fn parse_opt_slice_step(&mut self) -> Option<Box<Expr>> {
        if !self.eat(SyntaxKind::Colon) {
            return None;
        }
        if matches!(self.cur().kind, SyntaxKind::Comma | SyntaxKind::RBracket) {
            None
        } else {
            Some(Box::new(self.parse_expr()))
        }
    }

    fn make_slice(&mut self, start: Option<Expr>, inclusive: bool) -> IndexItem {
        let end = self.parse_opt_slice_end();
        let step = self.parse_opt_slice_step();
        IndexItem::Slice {
            start: start.map(Box::new),
            end,
            step,
            inclusive,
        }
    }

    fn parse_index_item(&mut self) -> IndexItem {
        if self.eat(SyntaxKind::Colon) || self.eat(SyntaxKind::DotDot) {
            return self.make_slice(None, false);
        }
        if self.eat(SyntaxKind::DotDotEq) {
            return self.make_slice(None, true);
        }
        let first = self.parse_expr();
        if let Expr::Range {
            start,
            end,
            inclusive,
            ..
        } = first
        {
            let step = self.parse_opt_slice_step();
            return IndexItem::Slice {
                start: Some(start),
                end: Some(end),
                step,
                inclusive,
            };
        }
        if self.eat(SyntaxKind::Colon) || self.eat(SyntaxKind::DotDot) {
            return self.make_slice(Some(first), false);
        }
        if self.eat(SyntaxKind::DotDotEq) {
            return self.make_slice(Some(first), true);
        }
        if self.at(SyntaxKind::DotDotDot) {
            self.diags.push(prpl_diag::syntax::slice_ellipsis(
                self.file,
                self.cur().line,
            ));
            self.bump();
            return self.make_slice(Some(first), true);
        }
        if self.at(SyntaxKind::Comma)
            && matches!(self.peek_kind(1), SyntaxKind::Comma | SyntaxKind::Eq)
        {
            self.diags
                .push(prpl_diag::syntax::slice_commas(self.file, self.cur().line));
            self.bump();
            let _ = self.eat(SyntaxKind::Comma);
            let inclusive = self.eat(SyntaxKind::Eq);
            return self.make_slice(Some(first), inclusive);
        }
        IndexItem::Single(first)
    }

    fn parse_primary(&mut self) -> Expr {
        let line = self.cur().line;
        match self.cur().kind {
            SyntaxKind::IntLit => self.parse_int_lit(),
            SyntaxKind::FloatLit => self.parse_float_lit(),
            SyntaxKind::DecLit => {
                let raw = self.bump().text.replace('_', "");
                let raw = raw[..raw.len().saturating_sub(1)].to_owned();
                Expr::Decimal { raw, line }
            }
            SyntaxKind::KwTrue | SyntaxKind::KwFalse => {
                let value = self.bump().kind == SyntaxKind::KwTrue;
                Expr::Bool { value, line }
            }
            SyntaxKind::KwNull => {
                self.bump();
                Expr::Null { line }
            }
            SyntaxKind::StringLit | SyntaxKind::RawStringLit => self.parse_string_expr(),
            SyntaxKind::Ident => Expr::Ident {
                span: Some(self.cur().span),
                name: self.bump().text,
                line,
            },
            SyntaxKind::LBracket => self.parse_list_lit(),
            SyntaxKind::LBrace => self.parse_record_lit(),
            SyntaxKind::LParen => {
                self.bump();
                self.skip_newlines();
                let inner = self.parse_expr();
                self.skip_newlines();
                self.expect(SyntaxKind::RParen, "')'");
                inner
            }
            _ => {
                self.diags.push(prpl_diag::syntax::expected_expression(
                    self.file,
                    self.cur().line,
                    &self.cur().text,
                ));
                self.bump();
                Expr::Null { line }
            }
        }
    }

    fn parse_int_lit(&mut self) -> Expr {
        let tok = self.bump();
        let line = tok.line;
        let Some(value) = prpl_constants::integer::expression(&tok.text) else {
            self.diags
                .push(prpl_diag::range::integer_literal_overflow(self.file, line));
            return Expr::Null { line };
        };
        let unit = self.parse_opt_unit_suffix(tok.span.end);
        Expr::Int { value, unit, line }
    }

    fn parse_float_lit(&mut self) -> Expr {
        let tok = self.bump();
        let line = tok.line;
        let value = tok.text.replace('_', "").parse::<f64>().unwrap_or(0.0);
        let unit = self.parse_opt_unit_suffix(tok.span.end);
        Expr::Float { value, unit, line }
    }

    fn parse_opt_unit_suffix(&mut self, prev_end: usize) -> Option<String> {
        if self.at(SyntaxKind::Lt) && self.cur().span.start == prev_end {
            self.bump();
            Some(self.scan_unit_until_gt())
        } else {
            None
        }
    }

    fn parse_list_lit(&mut self) -> Expr {
        let line = self.bump().line;
        self.skip_newlines();
        let mut items = Vec::new();
        while !self.at(SyntaxKind::RBracket) && !self.at(SyntaxKind::Eof) {
            let is_spread = self.eat(SyntaxKind::DotDotDot);
            items.push((is_spread, self.parse_expr()));
            self.skip_newlines();
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(SyntaxKind::RBracket, "']'");
        Expr::List { items, line }
    }

    fn parse_record_lit(&mut self) -> Expr {
        let line = self.bump().line;
        self.skip_newlines();
        let mut fields = Vec::new();
        while !self.at(SyntaxKind::RBrace) && !self.at(SyntaxKind::Eof) {
            if self.eat(SyntaxKind::DotDotDot) {
                fields.push(RecordFieldInit::Spread(self.parse_expr()));
            } else if self.at(SyntaxKind::StringLit) || self.at(SyntaxKind::RawStringLit) {
                let tok = self.bump();
                let trim = if tok.text.starts_with("\"\"\"") { 3 } else { 1 };
                let name = tok.text[trim..tok.text.len().saturating_sub(trim)].to_owned();
                self.expect(SyntaxKind::Colon, "':'");
                let value = self.parse_expr();
                fields.push(RecordFieldInit::Field { name, value });
            } else {
                let (fline, span) = (self.cur().line, Some(self.cur().span));
                let name = self.expect_field_name();
                let value = if self.eat(SyntaxKind::Colon) {
                    self.parse_expr()
                } else {
                    Expr::Ident {
                        span,
                        name: name.clone(),
                        line: fline,
                    }
                };
                fields.push(RecordFieldInit::Field { name, value });
            }
            self.skip_newlines();
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(SyntaxKind::RBrace, "'}'");
        Expr::Record { fields, line }
    }

    fn parse_string_expr(&mut self) -> Expr {
        let tok = self.bump();
        let line = tok.line;
        if tok.kind == SyntaxKind::RawStringLit {
            let inner = tok
                .text
                .strip_prefix('`')
                .and_then(|s| s.strip_suffix('`'))
                .unwrap_or(&tok.text);
            return Expr::Str {
                parts: vec![StrPart::Literal(inner.to_owned())],
                multiline: inner.contains('\n'),
                line,
            };
        }
        let (inner, multiline) = if tok.text.starts_with("\"\"\"") {
            let s = tok
                .text
                .strip_prefix("\"\"\"")
                .and_then(|s| s.strip_suffix("\"\"\""))
                .unwrap_or(&tok.text);
            (s, true)
        } else {
            let s = tok
                .text
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(&tok.text);
            (s, false)
        };
        let parts =
            self.split_interpolations(inner, line, tok.span.start + if multiline { 3 } else { 1 });
        Expr::Str {
            parts,
            multiline,
            line,
        }
    }

    fn split_interpolations(
        &mut self,
        inner: &str,
        mut line: usize,
        origin: usize,
    ) -> Vec<StrPart> {
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut chars = inner.char_indices();
        while let Some((offset, ch)) = chars.next() {
            match ch {
                '\\' => {
                    let escaped = chars.next().map_or('\\', |(_, next)| next);
                    line += usize::from(escaped == '\n');
                    literal.push(decode_escape(escaped));
                }
                '{' => {
                    if !literal.is_empty() {
                        parts.push(StrPart::Literal(std::mem::take(&mut literal)));
                    }
                    let opening_line = line;
                    let Some(end) = interpolation_end(&mut chars, &mut line) else {
                        self.diags
                            .push(prpl_diag::syntax::unterminated_interpolation(
                                self.file,
                                opening_line,
                            ));
                        break;
                    };
                    let expr = self.interpolated_expr(
                        &inner[offset + 1..end],
                        opening_line,
                        origin + offset + 1,
                    );
                    parts.push(StrPart::Interp(expr));
                }
                _ => {
                    literal.push(ch);
                    line += usize::from(ch == '\n');
                }
            }
        }
        if !literal.is_empty() || parts.is_empty() {
            parts.push(StrPart::Literal(literal));
        }
        parts
    }

    fn interpolated_expr(&mut self, source: &str, line: usize, origin: usize) -> Expr {
        let (expr_src, fmt_spec) = split_interp_format_spec(source);
        let sub = parse_source(
            expr_src,
            self.file,
            self.bindings.as_deref_mut(),
            origin,
            line,
        );
        let clean = sub.diags.is_empty();
        self.diags.extend(sub.diags);
        let mut items = sub.program.items.into_iter();
        if let (Some(crate::ast::Item::Stmt(crate::ast::Stmt::Expr { expr, .. })), None) =
            (items.next(), items.next())
        {
            return match fmt_spec {
                Some(spec) => Expr::Call {
                    callee: Box::new(Expr::Field {
                        span: None,
                        value: Box::new(expr),
                        field: "fmt".to_owned(),
                        line,
                    }),
                    args: vec![(
                        false,
                        Expr::Str {
                            parts: vec![StrPart::Literal(spec.to_owned())],
                            multiline: false,
                            line,
                        },
                    )],
                    line,
                },
                None => expr,
            };
        }
        if clean {
            self.diags
                .push(prpl_diag::syntax::invalid_interpolation(self.file, line));
        }
        Expr::Null { line }
    }

    pub(crate) fn parse_pattern(&mut self) -> Pattern {
        if !self.enter_depth() {
            self.leave_depth();
            return Pattern::Ident("_".to_owned());
        }
        let res = if self.at(SyntaxKind::LBrace) {
            self.parse_rec_pattern()
        } else if self.at(SyntaxKind::LBracket) {
            self.parse_list_pattern()
        } else {
            Pattern::Ident(self.binding_name("name"))
        };
        self.leave_depth();
        res
    }

    fn record_binding(&mut self, name: &str, span: crate::Span) {
        if let Some(bindings) = &mut self.bindings
            && name != "_"
        {
            bindings.push(crate::parser::PatternBinding {
                name: name.to_owned(),
                span,
            });
        }
    }

    fn binding_name(&mut self, context: &str) -> String {
        let span = self.cur().span;
        let name = self.expect_ident(context);
        self.record_binding(&name, span);
        name
    }

    fn parse_rec_pattern(&mut self) -> Pattern {
        self.bump();
        self.skip_newlines();
        let mut fields = Vec::new();
        while !self.at(SyntaxKind::RBrace) && !self.at(SyntaxKind::Eof) {
            if self.eat(SyntaxKind::DotDotDot) {
                fields.push(RecPatField::Rest(self.binding_name("rest name")));
            } else {
                let span = self.cur().span;
                let name = self.expect_field_name();
                let pat = if self.eat(SyntaxKind::Colon) {
                    self.parse_pattern()
                } else {
                    self.record_binding(&name, span);
                    Pattern::Ident(name.clone())
                };
                let default = if self.eat(SyntaxKind::Eq) {
                    Some(self.parse_expr())
                } else {
                    None
                };
                fields.push(RecPatField::Field { name, pat, default });
            }
            self.skip_newlines();
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(SyntaxKind::RBrace, "'}'");
        Pattern::Record(fields)
    }

    fn parse_list_pattern(&mut self) -> Pattern {
        self.bump();
        self.skip_newlines();
        let mut items = Vec::new();
        while !self.at(SyntaxKind::RBracket) && !self.at(SyntaxKind::Eof) {
            if self.eat(SyntaxKind::DotDotDot) {
                items.push(ListPatItem::Rest(self.binding_name("rest name")));
            } else {
                let pat = self.parse_pattern();
                let default = if self.eat(SyntaxKind::Eq) {
                    Some(self.parse_expr())
                } else {
                    None
                };
                items.push(ListPatItem::Item { pat, default });
            }
            self.skip_newlines();
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(SyntaxKind::RBracket, "']'");
        Pattern::List(items)
    }
}
