//! Recursive-descent parser for PRPL (`prpl.gbnf`), producing both a lossless
//! `rowan` CST and a typed `Program` AST.

use crate::ast::{
    ArrayDim, AssignOp, Block, Decorator, ElseBranch, EnumDecl, ExternDecl, FnDecl, Item,
    LimitBound, Param, Program, ProveDecl, RecordFieldDecl, RetType, Stmt, TestDecl, TypeArg,
    TypeDecl, TypeExpr, TypeParam, Variant,
};
use crate::cst::{SyntaxNode, build_lossless_cst};
use crate::lexer::lex;
use crate::token::{Span, SyntaxKind, Token};
use prpl_diag::Diagnostic;

/// Result of parsing a PRPL source file.
#[derive(Debug, Clone)]
pub struct ParseOutput {
    /// Lossless concrete syntax tree (`cst.text() == source`).
    pub cst: SyntaxNode,
    /// Parsed abstract syntax tree.
    pub program: Program,
    /// Lexical and syntax diagnostics.
    pub diags: Vec<Diagnostic>,
}

/// Hard maximum UTF-8 source length accepted by the lexer/parser (`THREAT_MODEL.md` §5).
pub const MAX_SOURCE_BYTES: usize = 16 * 1024 * 1024;
/// Hard maximum syntactic nesting depth (`THREAT_MODEL.md` §5, safe on 2 MiB debug & WASM stacks).
pub const MAX_PARSE_DEPTH: usize = 96;

/// Parse UTF-8 PRPL source text into CST, AST, and diagnostics.
pub fn parse(source: &str, file: &str) -> ParseOutput {
    if source.len() > MAX_SOURCE_BYTES {
        let diag = Diagnostic::error(
            "E001",
            file,
            1,
            format!("source file exceeds maximum size of {MAX_SOURCE_BYTES} bytes"),
            "Large inputs are bounded to prevent compiler resource exhaustion.",
            "Split the file into smaller PRPL modules.",
        );
        return ParseOutput {
            cst: build_lossless_cst(&[]),
            program: Program { items: Vec::new() },
            diags: vec![diag],
        };
    }
    let (raw_tokens, mut diags) = lex(source, file);
    let cst = build_lossless_cst(&raw_tokens);
    let mut parser = Parser::new(raw_tokens, file, &mut diags);
    let program = parser.parse_program();
    ParseOutput {
        cst,
        program,
        diags,
    }
}

pub(crate) struct Parser<'a> {
    pub(crate) tokens: Vec<Token>,
    pub(crate) pos: usize,
    pub(crate) file: &'a str,
    pub(crate) diags: &'a mut Vec<Diagnostic>,
    pub(crate) depth: usize,
    pub(crate) depth_exceeded: bool,
    pub(crate) matching_rparen: Vec<Option<usize>>,
}

impl<'a> Parser<'a> {
    fn new(raw_tokens: Vec<Token>, file: &'a str, diags: &'a mut Vec<Diagnostic>) -> Self {
        let tokens: Vec<Token> = raw_tokens
            .into_iter()
            .filter(|t| !matches!(t.kind, SyntaxKind::Whitespace | SyntaxKind::Comment))
            .collect();
        let mut matching_rparen = vec![None; tokens.len()];
        let mut paren_stack: Vec<usize> = Vec::new();
        for (idx, tok) in tokens.iter().enumerate() {
            match tok.kind {
                SyntaxKind::LParen => paren_stack.push(idx),
                SyntaxKind::RParen => {
                    if let Some(open) = paren_stack.pop() {
                        matching_rparen[open] = Some(idx);
                    }
                }
                _ => {}
            }
        }
        Self {
            tokens,
            pos: 0,
            file,
            diags,
            depth: 0,
            depth_exceeded: false,
            matching_rparen,
        }
    }

    pub(crate) fn enter_depth(&mut self) -> bool {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            if !self.depth_exceeded {
                self.depth_exceeded = true;
                let line = self.cur().line;
                self.diags.push(Diagnostic::error(
                    "E001",
                    self.file,
                    line,
                    format!("nesting depth exceeds maximum of {MAX_PARSE_DEPTH}"),
                    "Deeply nested syntax is bounded to prevent stack overflow.",
                    "Flatten deeply nested blocks, types, or expressions.",
                ));
            }
            self.pos = self.tokens.len().saturating_sub(1);
            return false;
        }
        true
    }

    pub(crate) fn leave_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    pub(crate) fn cur(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().expect("eof token always present"))
    }

    pub(crate) fn peek_kind(&self, offset: usize) -> SyntaxKind {
        self.tokens
            .get(self.pos + offset)
            .map_or(SyntaxKind::Eof, |t| t.kind)
    }

    pub(crate) fn at(&self, kind: SyntaxKind) -> bool {
        self.cur().kind == kind
    }

    pub(crate) fn bump(&mut self) -> Token {
        let tok = self.cur().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    pub(crate) fn eat(&mut self, kind: SyntaxKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    pub(crate) fn skip_newlines(&mut self) {
        while matches!(
            self.cur().kind,
            SyntaxKind::Newline | SyntaxKind::DocComment
        ) {
            self.bump();
        }
    }

    pub(crate) fn skip_blank_lines(&mut self) {
        while self.at(SyntaxKind::Newline) {
            self.bump();
        }
    }

    pub(crate) fn collect_doc_comments(&mut self) -> Vec<String> {
        let mut docs = Vec::new();
        loop {
            while self.at(SyntaxKind::Newline) {
                self.bump();
            }
            if self.at(SyntaxKind::DocComment) {
                let raw = self.bump().text;
                let stripped = raw.strip_prefix("///").unwrap_or(&raw);
                let line = stripped.strip_prefix(' ').unwrap_or(stripped);
                docs.push(line.to_owned());
            } else {
                break;
            }
        }
        docs
    }

    pub(crate) fn error_here(&mut self, msg: &str, why: &str, fix: &str) {
        let line = self.cur().line;
        self.diags
            .push(Diagnostic::error("E001", self.file, line, msg, why, fix));
    }

    pub(crate) fn expect(&mut self, kind: SyntaxKind, what: &str) -> bool {
        if self.eat(kind) {
            true
        } else {
            self.error_here(
                &format!("expected {what}"),
                &format!("Found '{}' instead of {what}.", self.cur().text),
                &format!("Add {what} here."),
            );
            false
        }
    }

    pub(crate) fn expect_ident(&mut self, context: &str) -> String {
        if self.at(SyntaxKind::Ident) {
            return self.bump().text;
        }
        if self.cur().kind.is_keyword() {
            let word = self.bump().text;
            self.error_here(
                &format!("'{word}' is a reserved word"),
                "Reserved words cannot be used as names in PRPL.",
                &format!("Rename {context} to a non-reserved word."),
            );
            return word;
        }
        self.error_here(
            &format!("expected {context}"),
            &format!("Found '{}' instead of a name.", self.cur().text),
            &format!("Write a valid {context} name."),
        );
        String::new()
    }

    pub(crate) fn expect_field_name(&mut self) -> String {
        if self.at(SyntaxKind::Ident) || self.cur().kind.is_keyword() {
            return self.bump().text;
        }
        self.expect_ident("field name")
    }

    pub(crate) fn expect_stmt_end(&mut self) {
        if self.at(SyntaxKind::Semicolon) {
            self.error_here(
                "semicolons are not allowed",
                "PRPL puts one statement on each line without semicolons.",
                "Remove the semicolon.",
            );
            self.bump();
            return;
        }
        if matches!(
            self.cur().kind,
            SyntaxKind::Newline | SyntaxKind::RBrace | SyntaxKind::Eof
        ) {
            return;
        }
        self.error_here(
            "expected end of line",
            &format!("Unexpected '{}' after statement.", self.cur().text),
            "Put the next statement on a new line.",
        );
        self.recover_line();
    }

    fn recover_line(&mut self) {
        while !matches!(
            self.cur().kind,
            SyntaxKind::Newline | SyntaxKind::RBrace | SyntaxKind::Eof
        ) {
            self.bump();
        }
    }

    fn parse_program(&mut self) -> Program {
        let mut items = Vec::new();
        while !self.at(SyntaxKind::Eof) {
            let before = self.pos;
            let docs = self.collect_doc_comments();
            if self.at(SyntaxKind::Eof) {
                break;
            }
            if let Some(item) = self.parse_top_item(docs) {
                items.push(item);
            } else {
                self.recover_line();
            }
            self.skip_blank_lines();
            if self.pos == before && !self.at(SyntaxKind::Eof) {
                self.bump();
            }
        }
        Program { items }
    }

    fn parse_top_item(&mut self, docs: Vec<String>) -> Option<Item> {
        let decorators = self.parse_decorators();
        if self.at(SyntaxKind::Eof) {
            return None;
        }
        match self.cur().kind {
            SyntaxKind::KwUse => Some(self.parse_use()),
            SyntaxKind::KwExport => Some(self.parse_export(docs, decorators)),
            SyntaxKind::KwType => Some(Item::TypeDecl(self.parse_type_decl(decorators))),
            SyntaxKind::KwEnum => Some(Item::EnumDecl(self.parse_enum_decl(decorators))),
            SyntaxKind::KwFn => Some(Item::FnDecl(self.parse_fn_decl(docs, decorators))),
            SyntaxKind::KwExtern => Some(Item::ExternDecl(self.parse_extern_decl(decorators))),
            SyntaxKind::KwTest => Some(Item::TestDecl(self.parse_test_decl(docs, decorators))),
            SyntaxKind::KwProve => Some(Item::ProveDecl(self.parse_prove_decl(decorators))),
            _ => Some(Item::Stmt(self.parse_stmt_with_decorators(decorators))),
        }
    }

    pub(crate) fn parse_decorators(&mut self) -> Vec<Decorator> {
        let mut decs = Vec::new();
        while self.at(SyntaxKind::At) {
            let line = self.bump().line;
            let name = self.expect_ident("decorator name");
            let mut args = Vec::new();
            if self.eat(SyntaxKind::LParen) {
                self.skip_newlines();
                while !self.at(SyntaxKind::RParen) && !self.at(SyntaxKind::Eof) {
                    args.push(self.parse_expr());
                    self.skip_newlines();
                    if !self.eat(SyntaxKind::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(SyntaxKind::RParen, "')'");
            }
            decs.push(Decorator { name, args, line });
            self.skip_blank_lines();
        }
        decs
    }

    fn parse_use(&mut self) -> Item {
        let line = self.bump().line;
        let path = self.expect_plain_string("package path");
        self.expect_stmt_end();
        Item::Use { path, line }
    }

    fn parse_export(&mut self, docs: Vec<String>, decorators: Vec<Decorator>) -> Item {
        let line = self.bump().line;
        let inner = match self.cur().kind {
            SyntaxKind::KwType => Item::TypeDecl(self.parse_type_decl(Vec::new())),
            SyntaxKind::KwEnum => Item::EnumDecl(self.parse_enum_decl(Vec::new())),
            SyntaxKind::KwFn => Item::FnDecl(self.parse_fn_decl(docs, Vec::new())),
            SyntaxKind::KwLet => Item::Stmt(self.parse_let_stmt(Vec::new())),
            _ => {
                self.error_here(
                    "expected declaration after export",
                    "Only type, enum, fn, or let can be exported.",
                    "Write export fn, export type, export enum, or export let.",
                );
                return Item::Use {
                    path: String::new(),
                    line,
                };
            }
        };
        Item::Export {
            decorators,
            item: Box::new(inner),
            line,
        }
    }

    fn parse_type_decl(&mut self, decorators: Vec<Decorator>) -> TypeDecl {
        let line = self.bump().line;
        let name = self.expect_ident("type name");
        let tparams = self.parse_opt_type_params();
        self.expect(SyntaxKind::Eq, "'='");
        let ty = self.parse_type_expr();
        self.expect_stmt_end();
        TypeDecl {
            decorators,
            name,
            tparams,
            ty,
            line,
        }
    }

    fn parse_enum_decl(&mut self, decorators: Vec<Decorator>) -> EnumDecl {
        let line = self.bump().line;
        let name = self.expect_ident("enum name");
        let tparams = self.parse_opt_type_params();
        self.expect(SyntaxKind::LBrace, "'{'");
        self.skip_newlines();
        let mut variants = Vec::new();
        while !self.at(SyntaxKind::RBrace) && !self.at(SyntaxKind::Eof) {
            let before = self.pos;
            let vline = self.cur().line;
            let vname = self.expect_ident("variant name");
            let mut fields = Vec::new();
            if self.eat(SyntaxKind::LParen) {
                self.skip_newlines();
                while !self.at(SyntaxKind::RParen) && !self.at(SyntaxKind::Eof) {
                    fields.push(self.parse_type_expr());
                    self.skip_newlines();
                    if !self.eat(SyntaxKind::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect(SyntaxKind::RParen, "')'");
            }
            variants.push(Variant {
                name: vname,
                fields,
                line: vline,
            });
            self.eat(SyntaxKind::Comma);
            self.skip_newlines();
            if self.pos == before {
                self.bump();
            }
        }
        self.expect(SyntaxKind::RBrace, "'}'");
        self.expect_stmt_end();
        EnumDecl {
            decorators,
            name,
            tparams,
            variants,
            line,
        }
    }

    fn parse_fn_decl(&mut self, doc: Vec<String>, decorators: Vec<Decorator>) -> FnDecl {
        let line = self.bump().line;
        let name = self.expect_ident("function name");
        let tparams = self.parse_opt_type_params();
        let params = self.parse_param_list();
        let ret = self.parse_opt_ret_type();
        let body = self.parse_block();
        let end_line = body.end_line;
        self.expect_stmt_end();
        FnDecl {
            doc,
            decorators,
            name,
            tparams,
            params,
            ret,
            body,
            line,
            end_line,
        }
    }

    fn parse_extern_decl(&mut self, decorators: Vec<Decorator>) -> ExternDecl {
        let line = self.bump().line;
        self.expect(SyntaxKind::KwFn, "'fn'");
        let name = self.expect_ident("extern function name");
        let params = self.parse_param_list();
        let ret = self.parse_opt_ret_type();
        self.expect_stmt_end();
        ExternDecl {
            decorators,
            name,
            params,
            ret,
            line,
        }
    }

    fn parse_test_decl(&mut self, doc: Vec<String>, decorators: Vec<Decorator>) -> TestDecl {
        let start_tok = self.bump();
        let line = start_tok.line;
        let start_byte = start_tok.span.start;
        let name = self.expect_plain_string("test name");
        let for_each = if self.eat(SyntaxKind::KwFor) {
            let pat = self.parse_pattern();
            self.expect(SyntaxKind::KwIn, "'in'");
            let iter = self.parse_expr();
            Some((pat, iter))
        } else {
            None
        };
        let body = self.parse_block();
        let end_byte = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map_or(start_byte, |t| t.span.end);
        self.expect_stmt_end();
        TestDecl {
            doc,
            decorators,
            name,
            for_each,
            body,
            span: Span {
                start: start_byte,
                end: end_byte,
            },
            line,
        }
    }

    fn parse_prove_decl(&mut self, decorators: Vec<Decorator>) -> ProveDecl {
        let line = self.bump().line;
        let name = self.expect_plain_string("prove name");
        let body = self.parse_block();
        self.expect_stmt_end();
        ProveDecl {
            decorators,
            name,
            body,
            line,
        }
    }

    fn parse_opt_type_params(&mut self) -> Vec<TypeParam> {
        if !self.eat(SyntaxKind::Lt) {
            return Vec::new();
        }
        let mut params = Vec::new();
        while !self.at(SyntaxKind::Gt) && !self.at(SyntaxKind::Eof) {
            let name = self.expect_ident("type parameter");
            let value_ty = if self.eat(SyntaxKind::Colon) {
                Some(self.parse_type_expr())
            } else {
                None
            };
            params.push(TypeParam { name, value_ty });
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
        }
        self.expect(SyntaxKind::Gt, "'>'");
        params
    }

    fn parse_param_list(&mut self) -> Vec<Param> {
        self.expect(SyntaxKind::LParen, "'('");
        self.skip_newlines();
        let mut params = Vec::new();
        while !self.at(SyntaxKind::RParen) && !self.at(SyntaxKind::Eof) {
            let line = self.cur().line;
            let is_rest = self.eat(SyntaxKind::DotDotDot);
            let is_mut = !is_rest && self.eat(SyntaxKind::KwMut);
            let pat = self.parse_pattern();
            let optional = self.eat(SyntaxKind::Question);
            self.expect(SyntaxKind::Colon, "':'");
            let ty = self.parse_type_expr();
            let default = if self.eat(SyntaxKind::Eq) {
                Some(self.parse_expr())
            } else {
                None
            };
            params.push(Param {
                is_rest,
                is_mut,
                pat,
                optional,
                ty,
                default,
                line,
            });
            self.skip_newlines();
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect(SyntaxKind::RParen, "')'");
        params
    }

    pub(crate) fn parse_opt_ret_type(&mut self) -> Option<RetType> {
        if !self.eat(SyntaxKind::Colon) {
            return None;
        }
        let is_yield = self.eat(SyntaxKind::KwYield);
        let ok_ty = self.parse_type_expr();
        let err_ty = if self.eat(SyntaxKind::KwOr) {
            Some(self.parse_type_expr())
        } else {
            None
        };
        Some(RetType {
            is_yield,
            ok_ty,
            err_ty,
        })
    }

    pub(crate) fn parse_block(&mut self) -> Block {
        let line = self.cur().line;
        if !self.enter_depth() {
            self.leave_depth();
            return Block {
                stmts: Vec::new(),
                line,
                end_line: line,
            };
        }
        self.expect(SyntaxKind::LBrace, "'{'");
        self.skip_newlines();
        let mut stmts = Vec::new();
        while !self.at(SyntaxKind::RBrace) && !self.at(SyntaxKind::Eof) && !self.depth_exceeded {
            let before = self.pos;
            let decs = self.parse_decorators();
            if self.at(SyntaxKind::RBrace) || self.at(SyntaxKind::Eof) {
                break;
            }
            stmts.push(self.parse_stmt_with_decorators(decs));
            self.skip_newlines();
            if self.pos == before {
                self.bump();
            }
        }
        let end_line = self.cur().line;
        if !self.depth_exceeded {
            self.expect(SyntaxKind::RBrace, "'}'");
        }
        self.leave_depth();
        Block {
            stmts,
            line,
            end_line,
        }
    }

    pub(crate) fn parse_stmt_with_decorators(&mut self, decorators: Vec<Decorator>) -> Stmt {
        match self.cur().kind {
            SyntaxKind::KwLet => self.parse_let_stmt(decorators),
            SyntaxKind::KwIf => self.parse_if_stmt(),
            SyntaxKind::KwReturn => self.parse_return_stmt(),
            SyntaxKind::KwYield => self.parse_yield_stmt(),
            SyntaxKind::KwDefer => self.parse_defer_stmt(),
            SyntaxKind::KwExit => self.parse_exit_stmt(),
            SyntaxKind::KwSkip => {
                let line = self.bump().line;
                self.expect_stmt_end();
                Stmt::Skip { line }
            }
            SyntaxKind::KwStop => {
                let line = self.bump().line;
                self.expect_stmt_end();
                Stmt::Stop { line }
            }
            _ => self.parse_expr_or_assign_stmt(),
        }
    }

    fn parse_let_stmt(&mut self, decorators: Vec<Decorator>) -> Stmt {
        let line = self.bump().line;
        let is_mut = self.eat(SyntaxKind::KwMut);
        let pat = self.parse_pattern();
        let ty = if self.eat(SyntaxKind::Colon) {
            Some(self.parse_type_expr())
        } else {
            None
        };
        self.expect(SyntaxKind::Eq, "'='");
        let value = self.parse_expr();
        self.expect_stmt_end();
        Stmt::Let {
            decorators,
            is_mut,
            pat,
            ty,
            value,
            line,
        }
    }

    fn parse_if_stmt(&mut self) -> Stmt {
        let line = self.bump().line;
        let cond = self.parse_expr();
        let then_block = self.parse_block();
        let else_branch = if self.eat(SyntaxKind::KwElse) {
            if self.at(SyntaxKind::KwIf) {
                Some(ElseBranch::ElseIf(Box::new(self.parse_if_stmt())))
            } else {
                Some(ElseBranch::Block(self.parse_block()))
            }
        } else {
            None
        };
        self.expect_stmt_end();
        Stmt::If {
            cond,
            then_block,
            else_branch,
            line,
        }
    }

    fn parse_return_stmt(&mut self) -> Stmt {
        let line = self.bump().line;
        let value = if matches!(
            self.cur().kind,
            SyntaxKind::Newline | SyntaxKind::RBrace | SyntaxKind::Eof | SyntaxKind::Semicolon
        ) {
            None
        } else {
            Some(self.parse_expr())
        };
        self.expect_stmt_end();
        Stmt::Return { value, line }
    }

    fn parse_yield_stmt(&mut self) -> Stmt {
        let line = self.bump().line;
        let value = self.parse_expr();
        self.expect_stmt_end();
        Stmt::Yield { value, line }
    }

    fn parse_defer_stmt(&mut self) -> Stmt {
        let line = self.bump().line;
        let expr = self.parse_expr();
        self.expect_stmt_end();
        Stmt::Defer { expr, line }
    }

    fn parse_exit_stmt(&mut self) -> Stmt {
        let line = self.bump().line;
        let message = if matches!(
            self.cur().kind,
            SyntaxKind::Newline | SyntaxKind::RBrace | SyntaxKind::Eof | SyntaxKind::Semicolon
        ) {
            None
        } else {
            Some(self.parse_expr())
        };
        self.expect_stmt_end();
        Stmt::Exit { message, line }
    }

    fn parse_expr_or_assign_stmt(&mut self) -> Stmt {
        let line = self.cur().line;
        let expr = self.parse_expr();
        let assign_op = match self.cur().kind {
            SyntaxKind::Eq => Some(AssignOp::Set),
            SyntaxKind::PlusEq => Some(AssignOp::Add),
            SyntaxKind::MinusEq => Some(AssignOp::Sub),
            SyntaxKind::StarEq => Some(AssignOp::Mul),
            SyntaxKind::SlashEq => Some(AssignOp::Div),
            _ => None,
        };
        if let Some(op) = assign_op {
            self.bump();
            let value = self.parse_expr();
            self.expect_stmt_end();
            Stmt::Assign {
                target: expr,
                op,
                value,
                line,
            }
        } else {
            self.expect_stmt_end();
            Stmt::Expr { expr, line }
        }
    }

    // ---- Type expressions ---------------------------------------------------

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
                let raw = self.bump().text.replace('_', "");
                let val = raw.parse::<usize>().unwrap_or(0);
                dims.push(ArrayDim::Fixed(val));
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
            let raw = self.bump().text.replace('_', "");
            let v = raw.parse::<i64>().unwrap_or(0);
            return Some(LimitBound::Int(if neg { -v } else { v }));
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
        let mut path = vec![self.expect_ident("type name")];
        if self.eat(SyntaxKind::Dot) {
            path.push(self.expect_ident("member type name"));
        }
        let args = self.parse_opt_type_args(path.last().map(String::as_str));
        TypeExpr::Named { path, args }
    }

    fn parse_record_type(&mut self) -> TypeExpr {
        self.bump();
        self.skip_newlines();
        let mut fields = Vec::new();
        while !self.at(SyntaxKind::RBrace) && !self.at(SyntaxKind::Eof) {
            let before = self.pos;
            let name = self.expect_field_name();
            let optional = self.eat(SyntaxKind::Question);
            self.expect(SyntaxKind::Colon, "':'");
            let ty = self.parse_type_expr();
            let default = if self.eat(SyntaxKind::Eq) {
                Some(self.parse_expr())
            } else {
                None
            };
            fields.push(RecordFieldDecl {
                name,
                optional,
                ty,
                default,
            });
            self.eat(SyntaxKind::Comma);
            self.skip_newlines();
            if self.pos == before {
                self.bump();
            }
        }
        self.expect(SyntaxKind::RBrace, "'}'");
        TypeExpr::Record(fields)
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
        while !self.at(SyntaxKind::Gt) && !self.at(SyntaxKind::Eof) {
            args.push(self.parse_one_type_arg());
            if !self.eat(SyntaxKind::Comma) {
                break;
            }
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

    pub(crate) fn expect_plain_string(&mut self, what: &str) -> String {
        if !self.at(SyntaxKind::StringLit) && !self.at(SyntaxKind::RawStringLit) {
            self.error_here(
                &format!("expected {what}"),
                &format!("Found '{}' instead of text.", self.cur().text),
                &format!("Write a quoted {what}."),
            );
            return String::new();
        }
        let tok = self.bump();
        if tok.kind == SyntaxKind::RawStringLit {
            return tok
                .text
                .strip_prefix('`')
                .and_then(|s| s.strip_suffix('`'))
                .unwrap_or(&tok.text)
                .to_owned();
        }
        unquote_plain(&tok.text)
    }
}

pub(crate) fn unquote_plain(raw: &str) -> String {
    let inner = raw
        .strip_prefix("\"\"\"")
        .and_then(|s| s.strip_suffix("\"\"\""))
        .or_else(|| raw.strip_prefix('`').and_then(|s| s.strip_suffix('`')))
        .or_else(|| raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('0') => out.push('\0'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(ch);
        }
    }
    out
}
