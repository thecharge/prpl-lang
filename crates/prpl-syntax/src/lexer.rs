//! UTF-8 longest-match lexer for PRPL (`S-LEX-1` to `S-LEX-8`).

use crate::simd_lex;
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
    fn new(src: &'a str, file: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            file,
            pos: 0,
            line: 1,
            col: 1,
            tokens: Vec::with_capacity(src.len() / 4 + 1),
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
                b'"' | b'\'' => self.scan_legacy_quote(line),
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
        let end = simd_lex::scan_ws_end(self.bytes, self.pos);
        self.col += end - self.pos;
        self.pos = end;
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
        let (end, non_ascii) = simd_lex::scan_comment_end(self.bytes, self.pos);
        if non_ascii {
            self.col += self.src[self.pos..end].chars().count();
        } else {
            self.col += end - self.pos;
        }
        self.pos = end;
        if is_doc {
            SyntaxKind::DocComment
        } else {
            SyntaxKind::Comment
        }
    }

    fn scan_legacy_quote(&mut self, start_line: usize) -> SyntaxKind {
        self.diags.push(prpl_diag::syntax::legacy_quote_string(
            self.file, start_line,
        ));
        let quote = self.bytes[self.pos];
        let triple = self.bytes[self.pos..].starts_with(br#"""""#);
        if triple {
            self.advance_byte();
            self.advance_byte();
            self.advance_byte();
            while self.pos < self.bytes.len() {
                if self.bytes[self.pos] == b'\\' {
                    self.advance_byte();
                    self.advance_char();
                    continue;
                }
                if self.bytes[self.pos..].starts_with(br#"""""#) {
                    self.advance_byte();
                    self.advance_byte();
                    self.advance_byte();
                    break;
                }
                self.advance_char();
            }
            return SyntaxKind::Error;
        }
        self.advance_byte();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'\\' {
                self.advance_byte();
                self.advance_char();
                continue;
            }
            if b == quote {
                self.advance_byte();
                break;
            }
            if b == b'\n' {
                break;
            }
            self.advance_char();
        }
        SyntaxKind::Error
    }

    fn scan_backtick_string(&mut self, start_line: usize) -> SyntaxKind {
        self.advance_byte();
        let mut brace_depth = 0usize;
        while self.pos < self.bytes.len() {
            let run_end = simd_lex::scan_backtick_run_end(self.bytes, self.pos);
            if run_end > self.pos {
                self.col += run_end - self.pos;
                self.pos = run_end;
                if self.pos >= self.bytes.len() {
                    break;
                }
            }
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
                b'`' if brace_depth > 0 => {
                    let nested_line = self.line;
                    let _ = self.scan_backtick_string(nested_line);
                }
                b'`' => {
                    self.advance_byte();
                    return SyntaxKind::StringLit;
                }
                _ => self.advance_char(),
            }
        }
        self.diags
            .push(prpl_diag::syntax::unterminated_text(self.file, start_line));
        SyntaxKind::Error
    }

    fn advance_while(&mut self, pred: impl Fn(u8) -> bool) {
        let start = self.pos;
        let mut i = start;
        while i < self.bytes.len() && pred(self.bytes[i]) {
            i += 1;
        }
        self.col += i - start;
        self.pos = i;
    }

    fn try_scan_prefixed_int(&mut self) -> bool {
        let Some(prefix) = prpl_constants::integer::Prefix::read(&self.bytes[self.pos..]) else {
            return false;
        };
        self.advance_byte();
        self.advance_byte();
        self.advance_while(|byte| prefix.accepts(byte));
        true
    }

    fn scan_float_exponent(&mut self) -> bool {
        if !matches!(self.peek_at(0), Some(b'e' | b'E')) {
            return false;
        }
        self.advance_byte();
        if matches!(self.peek_at(0), Some(b'+' | b'-')) {
            self.advance_byte();
        }
        self.advance_while(|b| b.is_ascii_digit());
        true
    }

    fn scan_number(&mut self) -> SyntaxKind {
        if self.try_scan_prefixed_int() {
            return SyntaxKind::IntLit;
        }
        self.advance_while(|b| b.is_ascii_digit() || b == b'_');
        let mut is_float = false;
        if self.peek_at(0) == Some(b'.') && self.peek_at(1).is_some_and(|b| b.is_ascii_digit()) {
            is_float = true;
            self.advance_byte();
            self.advance_while(|b| b.is_ascii_digit() || b == b'_');
        }
        if self.scan_float_exponent() {
            is_float = true;
        }
        if matches!(self.peek_at(0), Some(b'd' | b'D'))
            && !matches!(
                self.peek_at(1),
                Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')
            )
        {
            self.advance_byte();
            return SyntaxKind::DecLit;
        }
        if is_float {
            SyntaxKind::FloatLit
        } else {
            SyntaxKind::IntLit
        }
    }

    fn scan_ident(&mut self) -> SyntaxKind {
        let start = self.pos;
        let end = simd_lex::scan_ident_end(self.bytes, start);
        self.col += end - start;
        self.pos = end;
        let word = &self.src[start..end];
        SyntaxKind::keyword_from_str(word).unwrap_or(SyntaxKind::Ident)
    }

    fn scan_punct(&mut self, line: usize) -> SyntaxKind {
        let b0 = self.bytes[self.pos];
        let b1 = self.peek_at(1);
        let (kind, len) = if (b0, b1) == (b'.', Some(b'.')) {
            match self.peek_at(2) {
                Some(b'.') => (SyntaxKind::DotDotDot, 3),
                Some(b'=') => (SyntaxKind::DotDotEq, 3),
                _ => (SyntaxKind::DotDot, 2),
            }
        } else if let Some(kind) = paired_punct(b0, b1) {
            (kind, 2)
        } else {
            return self.scan_single_punct(b0, line);
        };
        for _ in 0..len {
            self.advance_byte();
        }
        kind
    }

    fn scan_single_punct(&mut self, b0: u8, line: usize) -> SyntaxKind {
        let kind = SINGLE_PUNCT[usize::from(b0)];
        if kind == SyntaxKind::Error {
            self.advance_char();
            self.diags
                .push(prpl_diag::syntax::unexpected_character(self.file, line));
            return kind;
        }
        self.advance_byte();
        kind
    }
}

const SINGLE_PUNCT: [SyntaxKind; 256] = {
    let mut table = [SyntaxKind::Error; 256];
    table[b'(' as usize] = SyntaxKind::LParen;
    table[b')' as usize] = SyntaxKind::RParen;
    table[b'[' as usize] = SyntaxKind::LBracket;
    table[b']' as usize] = SyntaxKind::RBracket;
    table[b'{' as usize] = SyntaxKind::LBrace;
    table[b'}' as usize] = SyntaxKind::RBrace;
    table[b',' as usize] = SyntaxKind::Comma;
    table[b':' as usize] = SyntaxKind::Colon;
    table[b'.' as usize] = SyntaxKind::Dot;
    table[b'?' as usize] = SyntaxKind::Question;
    table[b'@' as usize] = SyntaxKind::At;
    table[b';' as usize] = SyntaxKind::Semicolon;
    table[b'=' as usize] = SyntaxKind::Eq;
    table[b'<' as usize] = SyntaxKind::Lt;
    table[b'>' as usize] = SyntaxKind::Gt;
    table[b'+' as usize] = SyntaxKind::Plus;
    table[b'-' as usize] = SyntaxKind::Minus;
    table[b'*' as usize] = SyntaxKind::Star;
    table[b'/' as usize] = SyntaxKind::Slash;
    table[b'%' as usize] = SyntaxKind::Percent;
    table[b'^' as usize] = SyntaxKind::Caret;
    table[b'~' as usize] = SyntaxKind::Tilde;
    table[b'!' as usize] = SyntaxKind::Bang;
    table[b'&' as usize] = SyntaxKind::Amp;
    table[b'|' as usize] = SyntaxKind::Pipe;
    table
};

fn paired_punct(first: u8, second: Option<u8>) -> Option<SyntaxKind> {
    Some(match (first, second?) {
        (b'=', b'=') => SyntaxKind::EqEq,
        (b'=', b'>') => SyntaxKind::FatArrow,
        (b'!', b'=') => SyntaxKind::BangEq,
        (b'<', b'=') => SyntaxKind::LtEq,
        (b'>', b'=') => SyntaxKind::GtEq,
        (b'+', b'=') => SyntaxKind::PlusEq,
        (b'-', b'=') => SyntaxKind::MinusEq,
        (b'*', b'=') => SyntaxKind::StarEq,
        (b'/', b'=') => SyntaxKind::SlashEq,
        (b'&', b'&') => SyntaxKind::AmpAmp,
        (b'|', b'|') => SyntaxKind::PipePipe,
        (b'|', b'>') => SyntaxKind::PipeGt,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_scans_consume_digits_and_stop_at_the_next_token() {
        for (raw, expected) in [("42+", 2), ("0b10_1;", 6), ("0XAf_", 5), ("3_4.5e-2,", 8)] {
            let mut scanner = Lexer::new(raw, "numbers.prpl");
            scanner.scan_number();
            assert_eq!(scanner.pos, expected, "{raw}");
        }
    }

    #[test]
    fn backtick_strings_span_lines_and_reject_legacy_quotes() {
        let source = "`{1 +\n2}\nline2`";
        let (tokens, errors) = lex(source, "text.prpl");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(tokens[0].text, source);
        assert!(!lex("\"one\ntwo\"", "text.prpl").1.is_empty());
        assert!(!lex("'single'", "text.prpl").1.is_empty());
    }
}

#[test]
fn invalid_quote_recovery_consumes_one_literal_and_preserves_following_code() {
    for literal in [
        r#""a\"b""#,
        "'c'",
        r#""""a"b""c\"""d
e""""#,
        r#""""unfinished"#,
        "'open",
    ] {
        let src = format!("{literal}\nlet ok = true");
        let (tokens, errors) = lex(&src, "quotes.prpl");
        assert_eq!(errors.len(), 1, "{src}");
        assert_eq!(tokens[0].kind, SyntaxKind::Error);
        if literal.ends_with("unfinished") {
            assert_eq!(tokens[0].text, src);
        } else {
            assert_eq!(tokens[0].text, literal);
            assert!(
                tokens
                    .iter()
                    .any(|t| t.text == "let" && t.line == literal.lines().count() + 1)
            );
        }
    }
    let (tokens, errors) = lex("`a {f(`b {x}`)} c`", "nested.prpl");
    assert!(errors.is_empty());
    assert_eq!(tokens[0].kind, SyntaxKind::StringLit);
    assert_eq!(tokens[0].text, "`a {f(`b {x}`)} c`");
}
