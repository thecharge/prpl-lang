//! Recursive-descent parser for PRPL (`prpl.gbnf`), producing both a lossless
//! `rowan` CST and a typed `Program` AST.

use crate::ast::{
    AssignOp, Block, Decorator, ElseBranch, EnumDecl, ExternDecl, FnDecl, Item, Param, Program,
    ProveDecl, RetType, Stmt, TestDecl, TypeDecl, TypeParam, Variant,
};
use crate::cst::{SyntaxNode, build_lossless_cst};
use crate::lexer::lex;
use crate::token::{Span, SyntaxKind, Token};
use prpl_diag::Diagnostic;

/// A local name introduced by a pattern and its exact UTF-8 byte range.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PatternBinding {
    /// Local name after applying any field alias.
    pub name: String,
    /// Half-open range of the name in the original file.
    pub span: Span,
}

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
    parse_source(source, file, None, 0, 1)
}

/// Parse with source ranges for pattern bindings displayed by AST tools.
pub fn parse_with_bindings(source: &str, file: &str) -> (ParseOutput, Vec<PatternBinding>) {
    let mut bindings = Vec::new();
    let output = parse_source(source, file, Some(&mut bindings), 0, 1);
    (output, bindings)
}

/// Place sibling spans after the active buffer for file-local editor diagnostics.
pub fn parse_after(source: &str, file: &str, active: &str) -> ParseOutput {
    parse_source(
        source,
        file,
        None,
        active.len() + 1,
        active.lines().count() + 2,
    )
}

pub(crate) fn parse_source(
    source: &str,
    file: &str,
    bindings: Option<&mut Vec<PatternBinding>>,
    origin: usize,
    line: usize,
) -> ParseOutput {
    if source.len() > MAX_SOURCE_BYTES {
        let diag = prpl_diag::syntax::source_length(file, 1, MAX_SOURCE_BYTES);
        return ParseOutput {
            cst: build_lossless_cst(&[]),
            program: Program { items: Vec::new() },
            diags: vec![diag],
        };
    }
    let (mut raw_tokens, mut diags) = lex(source, file);
    let cst = build_lossless_cst(&raw_tokens);
    if origin != 0 {
        for token in &mut raw_tokens {
            token.span.start += origin;
            token.span.end += origin;
            token.line += line - 1;
        }
        for diagnostic in &mut diags {
            diagnostic.line += line - 1;
        }
    }
    let mut parser = Parser::new(raw_tokens, file, &mut diags, bindings);
    let mut program = parser.parse_program();
    if parser.diags.is_empty() {
        crate::imports::resolve(
            &mut program,
            &parser.tokens,
            parser.type_qualifiers,
            file,
            parser.diags,
        );
    }
    if parser.has_mapping && diags.is_empty() {
        crate::mapped::expand(&mut program, file, &mut diags);
    }
    if diags.is_empty() {
        crate::record_composition::expand(&mut program, file, &mut diags);
    }
    ParseOutput {
        cst,
        program,
        diags,
    }
}

pub(crate) struct Parser<'a> {
    pub(crate) type_qualifiers: Vec<(String, Span)>,
    pub(crate) has_mapping: bool,
    pub(crate) bindings: Option<&'a mut Vec<PatternBinding>>,
    pub(crate) tokens: Vec<Token>,
    pub(crate) pos: usize,
    pub(crate) file: &'a str,
    pub(crate) diags: &'a mut Vec<Diagnostic>,
    pub(crate) depth: usize,
    pub(crate) depth_exceeded: bool,
    // Operators built in loops also contribute to the recursive AST height.
    pub(crate) expr_height: usize,
    pub(crate) matching_rparen: Vec<Option<usize>>,
}

impl<'a> Parser<'a> {
    fn new(
        raw_tokens: Vec<Token>,
        file: &'a str,
        diags: &'a mut Vec<Diagnostic>,
        bindings: Option<&'a mut Vec<PatternBinding>>,
    ) -> Self {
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
            has_mapping: false,
            type_qualifiers: Vec::new(),
            bindings,
            tokens,
            pos: 0,
            file,
            diags,
            depth: 0,
            depth_exceeded: false,
            expr_height: 0,
            matching_rparen,
        }
    }

    pub(crate) fn enter_depth(&mut self) -> bool {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            self.reject_depth(self.cur().line);
            return false;
        }
        true
    }

    fn reject_depth(&mut self, line: usize) {
        if !self.depth_exceeded {
            self.depth_exceeded = true;
            self.diags.push(prpl_diag::syntax::nesting_depth(
                self.file,
                line,
                MAX_PARSE_DEPTH,
            ));
        }
        self.pos = self.tokens.len().saturating_sub(1);
    }

    // Sibling operands contribute their maximum, so a wide list or a
    // balanced expression can contain more than MAX_PARSE_DEPTH operators.
    pub(crate) fn extend_expr<T>(&mut self, line: usize, read: impl FnOnce(&mut Self) -> T) -> T {
        let left = std::mem::take(&mut self.expr_height);
        let right = read(self);
        self.expr_height = left.max(self.expr_height) + 1;
        if self.expr_height + self.depth > MAX_PARSE_DEPTH {
            self.reject_depth(line);
        }
        right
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

    pub(crate) fn expect(&mut self, kind: SyntaxKind, what: &str) -> bool {
        if self.eat(kind) {
            true
        } else {
            self.diags.push(prpl_diag::syntax::expected_token(
                self.file,
                self.cur().line,
                what,
                &self.cur().text,
            ));
            false
        }
    }

    pub(crate) fn expect_ident(&mut self, context: &str) -> String {
        if self.at(SyntaxKind::Ident) {
            return self.bump().text;
        }
        if self.cur().kind.is_keyword() {
            let word = self.bump().text;
            self.diags.push(prpl_diag::syntax::reserved_name(
                self.file,
                self.cur().line,
                &word,
                context,
            ));
            return word;
        }
        self.diags.push(prpl_diag::syntax::expected_name(
            self.file,
            self.cur().line,
            context,
            &self.cur().text,
        ));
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
            self.diags
                .push(prpl_diag::syntax::semicolon(self.file, self.cur().line));
            self.bump();
            return;
        }
        if matches!(
            self.cur().kind,
            SyntaxKind::Newline | SyntaxKind::RBrace | SyntaxKind::Eof
        ) {
            return;
        }
        self.diags.push(prpl_diag::syntax::expected_newline(
            self.file,
            self.cur().line,
            &self.cur().text,
        ));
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
        let path_span = self.cur().span;
        let path = self.expect_plain_string("package path");
        let alias = self.eat(SyntaxKind::KwAs).then(|| crate::ast::ImportAlias {
            references: Vec::new(),
            span: self.cur().span,
            name: self.expect_ident("import alias"),
        });
        self.expect_stmt_end();
        Item::Use {
            path,
            path_span,
            alias,
            line,
        }
    }

    fn parse_export(&mut self, docs: Vec<String>, decorators: Vec<Decorator>) -> Item {
        let line = self.bump().line;
        let inner = match self.cur().kind {
            SyntaxKind::KwType => Item::TypeDecl(self.parse_type_decl(Vec::new())),
            SyntaxKind::KwEnum => Item::EnumDecl(self.parse_enum_decl(Vec::new())),
            SyntaxKind::KwFn => Item::FnDecl(self.parse_fn_decl(docs, Vec::new())),
            SyntaxKind::KwLet => Item::Stmt(self.parse_let_stmt(Vec::new())),
            _ => {
                self.diags.push(prpl_diag::syntax::missing_export(
                    self.file,
                    self.cur().line,
                ));
                return Item::Use {
                    path: String::new(),
                    path_span: self.cur().span,
                    alias: None,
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

    pub(crate) fn expect_plain_string(&mut self, what: &str) -> String {
        if !self.at(SyntaxKind::StringLit) && !self.at(SyntaxKind::RawStringLit) {
            self.diags.push(prpl_diag::syntax::expected_text(
                self.file,
                self.cur().line,
                what,
                &self.cur().text,
            ));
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

#[cfg(test)]
mod binding_tests {
    use super::parse_with_bindings;

    #[test]
    fn pattern_spans_select_only_bound_names_in_original_utf8_source() {
        let source = "// Ω\r\nlet { station: [label, ...more], count, ...rest } = item\n";
        let (parsed, bindings) = parse_with_bindings(source, "pattern.prpl");
        assert!(parsed.diags.is_empty());
        let names = bindings.iter().map(|b| b.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names, ["label", "more", "count", "rest"]);
        for binding in bindings {
            assert_eq!(source[binding.span.start..binding.span.end], binding.name);
        }
    }
}

#[test]
fn depth_budget_recovers_after_balanced_nested_expressions() {
    let (tokens, mut diagnostics) = lex("42", "depth.prpl");
    let mut parser = Parser::new(tokens, "depth.prpl", &mut diagnostics, None);
    for _ in 0..MAX_PARSE_DEPTH {
        assert!(parser.enter_depth());
    }
    parser.leave_depth();
    assert!(parser.enter_depth());
    assert!(!parser.enter_depth());
    assert!(!parser.enter_depth());
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn plain_and_raw_import_names_and_signed_literals_are_distinct() {
    use crate::ast::Expr;
    for source in ["use `std/math`", "use `std/math`"] {
        let result = parse(source, "use.prpl");
        assert!(result.diags.is_empty(), "{:?}", result.diags);
    }
    assert!(!parse("use 1", "use.prpl").diags.is_empty());
    let result = parse("let n = -9223372036854775808", "min.prpl");
    assert!(result.diags.is_empty(), "{:?}", result.diags);
    assert!(matches!(
        &result.program.items[0],
        Item::Stmt(Stmt::Let {
            value: Expr::Int {
                value: i64::MIN,
                ..
            },
            ..
        })
    ));
    for literal in ["-3", "-2^2", "-0x8000000000000000"] {
        let result = parse(&format!("let n = {literal}"), "neg.prpl");
        assert!(
            matches!(
                &result.program.items[0],
                Item::Stmt(Stmt::Let {
                    value: Expr::Unary { .. },
                    ..
                })
            ),
            "{literal} {:?}",
            result.program
        );
    }
}
