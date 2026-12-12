//! Canonical PRPL formatter (`prpl fmt` and `prpl fmt --check`, `S-SYN-2`).
//!
//! Formats token streams to canonical spacing while preserving all comments and
//! blank lines, matching `prpl.gbnf`.

use crate::lexer::lex;
use crate::token::{SyntaxKind, Token};

/// Format PRPL source text into canonical form (`S-SYN-2`).
/// Returns the original source unchanged if lexical errors exist.
pub fn format_source(source: &str) -> String {
    let (tokens, diags) = lex(source, "<fmt>");
    if !diags.is_empty() {
        return source.to_owned();
    }
    let lines = split_into_lines(&tokens);
    let mut out = Vec::with_capacity(lines.len());
    let mut indent = 0usize;
    let mut blank_run = 0usize;

    for line_tokens in lines {
        let content: Vec<&Token> = line_tokens
            .iter()
            .filter(|t| t.kind != SyntaxKind::Whitespace)
            .collect();
        if content.is_empty() {
            blank_run += 1;
            if !out.is_empty() && blank_run == 1 {
                out.push(String::new());
            }
            continue;
        }
        blank_run = 0;

        let leading_close = content.first().is_some_and(|t| {
            matches!(
                t.kind,
                SyntaxKind::RBrace | SyntaxKind::RBracket | SyntaxKind::RParen
            )
        });
        if leading_close {
            indent = indent.saturating_sub(1);
        }

        let extra_pipe = usize::from(
            content
                .first()
                .is_some_and(|t| t.kind == SyntaxKind::PipeGt),
        );
        let rendered = format_line(&content);
        let pad = "    ".repeat(indent + extra_pipe);
        out.push(format!("{pad}{rendered}"));

        indent = update_indent(indent, &content, leading_close);
    }

    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    let mut result = out.join("\n");
    if !result.is_empty() {
        result.push('\n');
    }
    result
}

/// True when `source` already matches canonical `prpl fmt` output (`S-SYN-2`).
pub fn is_canonical(source: &str) -> bool {
    format_source(source) == source
}

fn split_into_lines(tokens: &[Token]) -> Vec<Vec<Token>> {
    let mut lines = Vec::new();
    let mut current = Vec::new();
    for tok in tokens {
        match tok.kind {
            SyntaxKind::Eof => break,
            SyntaxKind::Newline => {
                lines.push(std::mem::take(&mut current));
            }
            _ => current.push(tok.clone()),
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn update_indent(mut indent: usize, content: &[&Token], leading_close: bool) -> usize {
    let mut delta: isize = 0;
    for (idx, tok) in content.iter().enumerate() {
        if idx == 0 && leading_close {
            continue;
        }
        match tok.kind {
            SyntaxKind::LBrace | SyntaxKind::LBracket | SyntaxKind::LParen => delta += 1,
            SyntaxKind::RBrace | SyntaxKind::RBracket | SyntaxKind::RParen => delta -= 1,
            _ => {}
        }
    }
    if delta > 0 {
        indent = indent.saturating_add(delta.unsigned_abs());
    } else if delta < 0 {
        indent = indent.saturating_sub(delta.unsigned_abs());
    }
    indent
}

fn format_line(tokens: &[&Token]) -> String {
    let mut out = String::new();
    let mut angle_depth = 0usize;
    let mut prev_closed_angle = false;
    for (idx, tok) in tokens.iter().enumerate() {
        let closing_angle = tok.kind == SyntaxKind::Gt && angle_depth > 0;
        let opening_angle = idx > 0
            && tok.kind == SyntaxKind::Lt
            && tokens[idx - 1].span.end == tok.span.start
            && matches!(
                tokens[idx - 1].kind,
                SyntaxKind::Ident | SyntaxKind::IntLit | SyntaxKind::FloatLit
            )
            && has_matching_gt(tokens, idx);
        if idx > 0 {
            let prev = tokens[idx - 1];
            let prev2 = idx.checked_sub(2).map(|i| tokens[i]);
            let tight_angle = opening_angle
                || closing_angle
                || (prev.kind == SyntaxKind::Lt && angle_depth > 0)
                || (prev_closed_angle
                    && matches!(tok.kind, SyntaxKind::LParen | SyntaxKind::LBracket));
            if !tight_angle && needs_space(prev2, prev, tok, angle_depth > 0) {
                out.push(' ');
            }
        }
        if opening_angle {
            angle_depth += 1;
        } else if closing_angle {
            angle_depth -= 1;
        }
        prev_closed_angle = closing_angle;
        out.push_str(&tok.text);
    }
    out
}

fn has_matching_gt(tokens: &[&Token], lt_idx: usize) -> bool {
    let mut i = lt_idx + 1;
    while i < tokens.len() {
        match tokens[i].kind {
            SyntaxKind::Gt => return true,
            SyntaxKind::Eq
            | SyntaxKind::EqEq
            | SyntaxKind::BangEq
            | SyntaxKind::AmpAmp
            | SyntaxKind::PipePipe
            | SyntaxKind::LBrace
            | SyntaxKind::KwIf
            | SyntaxKind::KwFor => {
                return false;
            }
            _ => i += 1,
        }
    }
    false
}

fn needs_space(prev2: Option<&Token>, prev: &Token, cur: &Token, in_angle: bool) -> bool {
    use SyntaxKind as K;

    if matches!(cur.kind, K::Comment | K::DocComment) {
        return true;
    }
    // Never glue adjacent dot tokens (`..` + `...` -> `.....` re-lexes differently).
    if matches!(prev.kind, K::Dot | K::DotDot | K::DotDotDot)
        && matches!(cur.kind, K::Dot | K::DotDot | K::DotDotDot)
    {
        return true;
    }
    if matches!(
        prev.kind,
        K::At | K::Dot | K::DotDot | K::DotDotDot | K::Bang
    ) {
        return false;
    }
    if matches!(
        cur.kind,
        K::Comma | K::Colon | K::Dot | K::DotDot | K::Question | K::RParen | K::RBracket
    ) {
        return false;
    }
    if matches!(prev.kind, K::LParen | K::LBracket) {
        return false;
    }
    if prev.kind == K::LBrace {
        return cur.kind != K::RBrace;
    }
    if cur.kind == K::RBrace {
        return prev.kind != K::LBrace;
    }
    if cur.kind == K::LParen {
        return !matches!(prev.kind, K::Ident | K::KwFn | K::RParen | K::RBracket);
    }
    if cur.kind == K::LBracket {
        return !matches!(
            prev.kind,
            K::Ident | K::RParen | K::RBracket | K::StringLit | K::Question
        );
    }
    if prev.kind == K::Minus
        && is_unary_minus_ctx(prev2)
        && matches!(cur.kind, K::IntLit | K::FloatLit | K::Ident | K::LParen)
    {
        return false;
    }
    if in_angle && matches!(prev.kind, K::Slash | K::Caret | K::Star) {
        return false;
    }
    if in_angle && matches!(cur.kind, K::Slash | K::Caret | K::Star) {
        return false;
    }
    true
}

fn is_unary_minus_ctx(prev2: Option<&Token>) -> bool {
    use SyntaxKind as K;
    matches!(
        prev2.map(|t| t.kind),
        None | Some(
            K::LParen
                | K::LBracket
                | K::LBrace
                | K::Comma
                | K::Colon
                | K::Eq
                | K::EqEq
                | K::BangEq
                | K::Lt
                | K::LtEq
                | K::Gt
                | K::GtEq
                | K::Plus
                | K::Minus
                | K::Star
                | K::Slash
                | K::Percent
                | K::Caret
                | K::AmpAmp
                | K::PipePipe
                | K::FatArrow
                | K::KwReturn
                | K::KwYield
                | K::KwOr,
        )
    )
}
