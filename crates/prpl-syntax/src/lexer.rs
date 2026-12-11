//! UTF-8 longest-match lexer for PRPL (`S-LEX-1` to `S-LEX-8`).

use crate::token::{Span, SyntaxKind, Token};
use prpl_diag::Diagnostic;

/// Lex UTF-8 PRPL source text into a lossless token stream plus any lexical diagnostics.
pub fn lex(source: &str, file: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut state = Lexer::new(source, file);
    state.lex_all();
    (state.tokens, state.diags)
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    file: &'a str,
    pos: usize,
    line: usize,
    col: usize,
    tokens: Vec<Token>,
    diags: Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    const fn new(src: &'a str, file: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            file,
            pos: 0,
            line: 1,
            col: 1,
            tokens: Vec::new(),
            diags: Vec::new(),
        }
    }

    fn lex_all(&mut self) {
        while self.pos < self.bytes.len() {
            let start = self.pos;
            let line = self.line;
            let col = self.col;
            let b = self.bytes[self.pos];
            let kind = match b {
                b' ' | b'\t' => self.scan_whitespace(),
                b'\n' | b'\r' => self.scan_newline(),
                b'/' if self.peek_at(1) == Some(b'/') => self.scan_comment(),
                b'"' => self.scan_string(line),
                b'`' => self.scan_backtick_string(line),
                b'0'..=b'9' => self.scan_number(),
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.scan_ident(),
                _ => self.scan_punct(line),
            };
            self.tokens.push(Token {
                kind,
                text: self.src[start..self.pos].to_owned(),
                span: Span {
                    start,
                    end: self.pos,
                },
                line,
                col,
            });
        }
        self.tokens.push(Token {
            kind: SyntaxKind::Eof,
            text: String::new(),
            span: Span {
                start: self.pos,
                end: self.pos,
            },
            line: self.line,
            col: self.col,
        });
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    fn advance_byte(&mut self) {
        if self.pos < self.bytes.len() {
            if self.bytes[self.pos] == b'\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
            self.pos += 1;
        }
    }

    fn advance_char(&mut self) {
        if let Some(ch) = self.src[self.pos..].chars().next() {
            if ch == '\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
            self.pos += ch.len_utf8();
        }
    }

    fn scan_whitespace(&mut self) -> SyntaxKind {
        while matches!(self.peek_at(0), Some(b' ' | b'\t')) {
            self.advance_byte();
        }
        SyntaxKind::Whitespace
    }

    fn scan_newline(&mut self) -> SyntaxKind {
        if self.peek_at(0) == Some(b'\r') {
            self.advance_byte();
        }
        if self.peek_at(0) == Some(b'\n') {
            self.advance_byte();
        }
        SyntaxKind::Newline
    }

    fn scan_comment(&mut self) -> SyntaxKind {
        let is_doc = self.peek_at(2) == Some(b'/') && self.peek_at(3) != Some(b'/');
        while let Some(b) = self.peek_at(0) {
            if b == b'\n' || b == b'\r' {
                break;
            }
            self.advance_char();
        }
        if is_doc {
            SyntaxKind::DocComment
        } else {
            SyntaxKind::Comment
        }
    }

    fn scan_string(&mut self, start_line: usize) -> SyntaxKind {
        let triple = self.peek_at(1) == Some(b'"') && self.peek_at(2) == Some(b'"');
        if triple {
            self.advance_byte();
            self.advance_byte();
            self.advance_byte();
            return self.scan_triple_string(start_line);
        }
        self.advance_byte();
        let mut brace_depth = 0usize;
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'\\' => {
                    self.advance_byte();
                    self.advance_char();
                }
                b'{' => {
                    brace_depth += 1;
                    self.advance_byte();
                }
                b'}' if brace_depth > 0 => {
                    brace_depth -= 1;
                    self.advance_byte();
                }
                b'"' if brace_depth == 0 => {
                    self.advance_byte();
                    return SyntaxKind::StringLit;
                }
                b'\n' if brace_depth == 0 => {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        self.file,
                        start_line,
                        "unterminated text literal",
                        "Text literals must end before the end of the line.",
                        "Add a closing double quote or use triple quotes.",
                    ));
                    return SyntaxKind::Error;
                }
                _ => self.advance_char(),
            }
        }
        self.diags.push(Diagnostic::error(
            "E001",
            self.file,
            start_line,
            "unterminated text literal",
            "Reached end of file before closing quote.",
            "Add a closing double quote.",
        ));
        SyntaxKind::Error
    }

    fn scan_backtick_string(&mut self, start_line: usize) -> SyntaxKind {
        self.advance_byte();
        let mut brace_depth = 0usize;
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'\\' => {
                    self.advance_byte();
                    self.advance_char();
                }
                b'{' => {
                    brace_depth += 1;
                    self.advance_byte();
                }
                b'}' if brace_depth > 0 => {
                    brace_depth -= 1;
                    self.advance_byte();
                }
                b'`' if brace_depth == 0 => {
                    self.advance_byte();
                    return SyntaxKind::StringLit;
                }
                _ => self.advance_char(),
            }
        }
        self.diags.push(Diagnostic::error(
            "E001",
            self.file,
            start_line,
            "unterminated template literal",
            "Reached end of file before closing backtick.",
            "Add a closing backtick ` to end the template literal.",
        ));
        SyntaxKind::Error
    }

    fn scan_triple_string(&mut self, start_line: usize) -> SyntaxKind {
        while self.pos < self.bytes.len() {
            if self.bytes[self.pos] == b'\\' {
                self.advance_byte();
                self.advance_char();
                continue;
            }
            if self.bytes[self.pos] == b'"'
                && self.peek_at(1) == Some(b'"')
                && self.peek_at(2) == Some(b'"')
            {
                self.advance_byte();
                self.advance_byte();
                self.advance_byte();
                return SyntaxKind::StringLit;
            }
            self.advance_char();
        }
        self.diags.push(Diagnostic::error(
            "E001",
            self.file,
            start_line,
            "unterminated multiline text literal",
            "Reached end of file before closing triple quote.",
            "Add closing triple quotes.",
        ));
        SyntaxKind::Error
    }

    fn scan_number(&mut self) -> SyntaxKind {
        if self.bytes[self.pos] == b'0' && matches!(self.peek_at(1), Some(b'x' | b'X')) {
            self.advance_byte();
            self.advance_byte();
            while matches!(
                self.peek_at(0),
                Some(b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F' | b'_')
            ) {
                self.advance_byte();
            }
            return SyntaxKind::IntLit;
        }
        if self.bytes[self.pos] == b'0' && matches!(self.peek_at(1), Some(b'b' | b'B')) {
            self.advance_byte();
            self.advance_byte();
            while matches!(self.peek_at(0), Some(b'0' | b'1' | b'_')) {
                self.advance_byte();
            }
            return SyntaxKind::IntLit;
        }
        while matches!(self.peek_at(0), Some(b'0'..=b'9' | b'_')) {
            self.advance_byte();
        }
        let mut is_float = false;
        if self.peek_at(0) == Some(b'.') && matches!(self.peek_at(1), Some(b'0'..=b'9')) {
            is_float = true;
            self.advance_byte();
            while matches!(self.peek_at(0), Some(b'0'..=b'9' | b'_')) {
                self.advance_byte();
            }
        }
        if matches!(self.peek_at(0), Some(b'e' | b'E')) {
            is_float = true;
            self.advance_byte();
            if matches!(self.peek_at(0), Some(b'+' | b'-')) {
                self.advance_byte();
            }
            while matches!(self.peek_at(0), Some(b'0'..=b'9')) {
                self.advance_byte();
            }
        }
        if is_float {
            SyntaxKind::FloatLit
        } else {
            SyntaxKind::IntLit
        }
    }

    fn scan_ident(&mut self) -> SyntaxKind {
        let start = self.pos;
        while matches!(
            self.peek_at(0),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')
        ) {
            self.advance_byte();
        }
        let word = &self.src[start..self.pos];
        SyntaxKind::keyword_from_str(word).unwrap_or(SyntaxKind::Ident)
    }

    fn scan_punct(&mut self, line: usize) -> SyntaxKind {
        let b0 = self.bytes[self.pos];
        let b1 = self.peek_at(1);
        let b2 = self.peek_at(2);
        let (kind, len) = match (b0, b1, b2) {
            (b'.', Some(b'.'), Some(b'.')) => (SyntaxKind::DotDotDot, 3),
            (b'.', Some(b'.'), _) => (SyntaxKind::DotDot, 2),
            (b'=', Some(b'='), _) => (SyntaxKind::EqEq, 2),
            (b'=', Some(b'>'), _) => (SyntaxKind::FatArrow, 2),
            (b'!', Some(b'='), _) => (SyntaxKind::BangEq, 2),
            (b'<', Some(b'='), _) => (SyntaxKind::LtEq, 2),
            (b'>', Some(b'='), _) => (SyntaxKind::GtEq, 2),
            (b'+', Some(b'='), _) => (SyntaxKind::PlusEq, 2),
            (b'-', Some(b'='), _) => (SyntaxKind::MinusEq, 2),
            (b'*', Some(b'='), _) => (SyntaxKind::StarEq, 2),
            (b'/', Some(b'='), _) => (SyntaxKind::SlashEq, 2),
            (b'&', Some(b'&'), _) => (SyntaxKind::AmpAmp, 2),
            (b'|', Some(b'|'), _) => (SyntaxKind::PipePipe, 2),
            (b'|', Some(b'>'), _) => (SyntaxKind::PipeGt, 2),
            _ => return self.scan_single_punct(b0, line),
        };
        for _ in 0..len {
            self.advance_byte();
        }
        kind
    }

    fn scan_single_punct(&mut self, b0: u8, line: usize) -> SyntaxKind {
        let kind = match b0 {
            b'(' => SyntaxKind::LParen,
            b')' => SyntaxKind::RParen,
            b'[' => SyntaxKind::LBracket,
            b']' => SyntaxKind::RBracket,
            b'{' => SyntaxKind::LBrace,
            b'}' => SyntaxKind::RBrace,
            b',' => SyntaxKind::Comma,
            b':' => SyntaxKind::Colon,
            b'.' => SyntaxKind::Dot,
            b'?' => SyntaxKind::Question,
            b'@' => SyntaxKind::At,
            b';' => SyntaxKind::Semicolon,
            b'=' => SyntaxKind::Eq,
            b'<' => SyntaxKind::Lt,
            b'>' => SyntaxKind::Gt,
            b'+' => SyntaxKind::Plus,
            b'-' => SyntaxKind::Minus,
            b'*' => SyntaxKind::Star,
            b'/' => SyntaxKind::Slash,
            b'%' => SyntaxKind::Percent,
            b'^' => SyntaxKind::Caret,
            b'!' => SyntaxKind::Bang,
            b'&' => SyntaxKind::Amp,
            b'|' => SyntaxKind::Pipe,
            _ => {
                self.advance_char();
                self.diags.push(Diagnostic::error(
                    "E001",
                    self.file,
                    line,
                    "unexpected character",
                    "This character is not valid in PRPL syntax.",
                    "Remove or replace the invalid character.",
                ));
                return SyntaxKind::Error;
            }
        };
        self.advance_byte();
        kind
    }
}
