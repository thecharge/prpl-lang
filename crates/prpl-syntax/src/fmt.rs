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
    let mut prev_top_block_closed = false;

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
        let had_blank = blank_run > 0;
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

        if indent == 0
            && prev_top_block_closed
            && !had_blank
            && is_top_decl_start(content.first().copied())
            && !out.last().is_some_and(String::is_empty)
        {
            out.push(String::new());
        }

        let extra_cont = usize::from(content.first().is_some_and(|t| {
            matches!(
                t.kind,
                SyntaxKind::PipeGt | SyntaxKind::Dot | SyntaxKind::KwOr
            )
        }));
        let normalized = normalize_single_arg_lambdas(&content);
        let rendered = format_line(&normalized);
        let pad = "    ".repeat(indent + extra_cont);
        out.push(format!("{pad}{rendered}"));

        let closed_top =
            indent == 0 && content.last().is_some_and(|t| t.kind == SyntaxKind::RBrace);
        indent = update_indent(indent, &content, leading_close);
        prev_top_block_closed = closed_top && indent == 0;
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

fn is_top_decl_start(first: Option<&Token>) -> bool {
    matches!(
        first.map(|t| t.kind),
        Some(
            SyntaxKind::KwFn
                | SyntaxKind::KwType
                | SyntaxKind::KwEnum
                | SyntaxKind::KwTest
                | SyntaxKind::KwProve
                | SyntaxKind::KwExport
                | SyntaxKind::KwExtern
                | SyntaxKind::At
                | SyntaxKind::DocComment
        )
    )
}

fn normalize_single_arg_lambdas<'a>(tokens: &[&'a Token]) -> Vec<&'a Token> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0usize;
    while i < tokens.len() {
        if i + 3 < tokens.len()
            && tokens[i].kind == SyntaxKind::LParen
            && tokens[i + 1].kind == SyntaxKind::Ident
            && tokens[i + 2].kind == SyntaxKind::RParen
            && tokens[i + 3].kind == SyntaxKind::FatArrow
        {
            out.push(tokens[i + 1]);
            out.push(tokens[i + 3]);
            i += 4;
            continue;
        }
        out.push(tokens[i]);
        i += 1;
    }
    out
}

fn format_line(tokens: &[&Token]) -> String {
    let mut out = String::new();
    let mut angle_depth = 0usize;
    let mut prev_closed_angle = false;
    let mut delims: Vec<SyntaxKind> = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let closing_angle = tok.kind == SyntaxKind::Gt && angle_depth > 0;
        let opening_angle = idx > 0 && tok.kind == SyntaxKind::Lt && is_opening_angle(tokens, idx);
        let in_slice_brackets = delims.last().copied() == Some(SyntaxKind::LBracket);
        if idx > 0 {
            let prev = tokens[idx - 1];
            let prev2 = idx.checked_sub(2).map(|i| tokens[i]);
            let tight_angle = opening_angle
                || closing_angle
                || (prev.kind == SyntaxKind::Lt && angle_depth > 0)
                || (prev_closed_angle
                    && matches!(tok.kind, SyntaxKind::LParen | SyntaxKind::LBracket));
            if !tight_angle && needs_space(prev2, prev, tok, angle_depth > 0, in_slice_brackets) {
                out.push(' ');
            }
        }
        if opening_angle {
            angle_depth += 1;
        } else if closing_angle {
            angle_depth -= 1;
        }
        match tok.kind {
            SyntaxKind::LParen | SyntaxKind::LBracket | SyntaxKind::LBrace => {
                delims.push(tok.kind);
            }
            SyntaxKind::RParen | SyntaxKind::RBracket | SyntaxKind::RBrace => {
                let _ = delims.pop();
            }
            _ => {}
        }
        prev_closed_angle = closing_angle;
        out.push_str(&tok.text);
    }
    out
}

fn is_opening_angle(tokens: &[&Token], lt_idx: usize) -> bool {
    let prev = tokens[lt_idx - 1];
    let prev2 = lt_idx.checked_sub(2).map(|i| tokens[i]);
    if matches!(prev.kind, SyntaxKind::IntLit | SyntaxKind::FloatLit) {
        return is_unit_angle(tokens, lt_idx);
    }
    if prev.kind != SyntaxKind::Ident {
        return false;
    }
    let type_like_ident = prev.text.starts_with(|c: char| c.is_ascii_uppercase())
        || matches!(prev.text.as_str(), "int" | "float")
        || prev2.is_some_and(|t| {
            matches!(
                t.kind,
                SyntaxKind::KwFn | SyntaxKind::KwType | SyntaxKind::KwEnum
            )
        });
    if !type_like_ident {
        return false;
    }
    has_type_arg_gt(tokens, lt_idx)
}

fn is_unit_angle(tokens: &[&Token], lt_idx: usize) -> bool {
    let Some(first) = tokens.get(lt_idx + 1) else {
        return false;
    };
    if first.kind != SyntaxKind::Ident {
        return false;
    }
    let mut i = lt_idx + 1;
    while i < tokens.len() {
        match tokens[i].kind {
            SyntaxKind::Gt => return true,
            SyntaxKind::Ident
            | SyntaxKind::Star
            | SyntaxKind::Slash
            | SyntaxKind::Caret
            | SyntaxKind::IntLit => i += 1,
            _ => return false,
        }
    }
    false
}

fn has_type_arg_gt(tokens: &[&Token], lt_idx: usize) -> bool {
    let mut i = lt_idx + 1;
    let mut nested = 0usize;
    if i >= tokens.len() || tokens[i].kind == SyntaxKind::Gt {
        return false;
    }
    while i < tokens.len() {
        match tokens[i].kind {
            SyntaxKind::Lt => {
                nested += 1;
                i += 1;
            }
            SyntaxKind::Gt => {
                if nested == 0 {
                    return true;
                }
                nested -= 1;
                i += 1;
            }
            SyntaxKind::Ident
            | SyntaxKind::IntLit
            | SyntaxKind::FloatLit
            | SyntaxKind::StringLit
            | SyntaxKind::RawStringLit
            | SyntaxKind::Comma
            | SyntaxKind::Colon
            | SyntaxKind::Slash
            | SyntaxKind::Star
            | SyntaxKind::Caret
            | SyntaxKind::LBracket
            | SyntaxKind::RBracket
            | SyntaxKind::Question
            | SyntaxKind::Dot
            | SyntaxKind::Minus => i += 1,
            _ => return false,
        }
    }
    false
}

fn needs_space(
    prev2: Option<&Token>,
    prev: &Token,
    cur: &Token,
    in_angle: bool,
    in_slice_brackets: bool,
) -> bool {
    use SyntaxKind as K;

    if matches!(cur.kind, K::Comment | K::DocComment) {
        return true;
    }
    // Never glue adjacent dot tokens (`..` + `...` -> `.....` re-lexes differently),
    // and never glue `..` + `=`/`==`/`=>` (`.. =` -> `..=` re-lexes as DotDotEq).
    if matches!(prev.kind, K::Dot | K::DotDot | K::DotDotEq | K::DotDotDot)
        && matches!(cur.kind, K::Dot | K::DotDot | K::DotDotEq | K::DotDotDot)
    {
        return true;
    }
    if prev.kind == K::DotDot && matches!(cur.kind, K::Eq | K::EqEq | K::FatArrow) {
        return true;
    }
    if prev.kind == K::Colon && in_slice_brackets {
        return false;
    }
    if matches!(
        prev.kind,
        K::At | K::Dot | K::DotDot | K::DotDotEq | K::DotDotDot | K::Bang
    ) {
        return false;
    }
    if matches!(
        cur.kind,
        K::Comma
            | K::Colon
            | K::Dot
            | K::DotDot
            | K::DotDotEq
            | K::Question
            | K::RParen
            | K::RBracket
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
            K::Ident | K::RParen | K::RBracket | K::StringLit | K::RawStringLit | K::Question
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
