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
    let mut prev_top_block_closed = false;

    for line_tokens in lines {
        let content: Vec<&Token> = line_tokens
            .iter()
            .filter(|t| t.kind != SyntaxKind::Whitespace)
            .collect();
        if content.is_empty() {
            if out.last().is_some_and(|line: &String| !line.is_empty()) {
                out.push(String::new());
            }
            continue;
        }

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
            && is_top_decl_start(content.first().copied())
            && !out.last().is_some_and(String::is_empty)
        {
            out.push(String::new());
        }

        out.push(render_indented_line(&content, indent));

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

/// Format PRPL source text and verify the output still parses cleanly (`MIS1`).
pub fn format_source_checked(
    source: &str,
    file: &str,
) -> Result<String, Vec<prpl_diag::Diagnostic>> {
    let formatted = format_source(source);
    let parsed = crate::parse(&formatted, file);
    if parsed.diags.is_empty() {
        Ok(formatted)
    } else {
        Err(parsed.diags)
    }
}

/// True when `source` already matches canonical `prpl fmt` output (`S-SYN-2`).
pub fn is_canonical(source: &str) -> bool {
    format_source(source) == source
}

fn render_indented_line(content: &[&Token], indent: usize) -> String {
    let extra_cont = usize::from(content.first().is_some_and(|t| {
        matches!(
            t.kind,
            SyntaxKind::PipeGt | SyntaxKind::Dot | SyntaxKind::KwOr
        )
    }));
    let normalized = normalize_single_arg_lambdas(content);
    let rendered = format_line(&normalized);
    let pad = "    ".repeat(indent + extra_cont);
    format!("{pad}{rendered}")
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
        let in_slice_brackets =
            delims.last().copied() == Some(SyntaxKind::LBracket) && !index_domain(tokens, idx);
        if idx > 0 {
            let tight_angle = opening_angle || closing_angle;
            if spaced_token(
                tokens,
                idx,
                angle_depth,
                prev_closed_angle,
                tight_angle,
                in_slice_brackets,
            ) {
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

fn spaced_token(
    tokens: &[&Token],
    index: usize,
    depth: usize,
    after_angle: bool,
    at_angle: bool,
    in_slice: bool,
) -> bool {
    let prev = tokens[index - 1];
    let tok = tokens[index];
    if prev.kind == tok.kind
        && matches!(tok.kind, SyntaxKind::Lt | SyntaxKind::Gt)
        && prev.span.end == tok.span.start
        && !after_angle
    {
        return false;
    }
    if let Some(space) = mapping_spacing(tokens, index) {
        return space;
    }
    if at_angle
        || (prev.kind == SyntaxKind::Lt && depth > 0)
        || (after_angle && matches!(tok.kind, SyntaxKind::LParen | SyntaxKind::LBracket))
    {
        return false;
    }
    let prev2 = index.checked_sub(2).map(|i| tokens[i]);
    if prev.text == "xor"
        && tok.kind == SyntaxKind::LParen
        && prev2.is_some_and(|t| {
            matches!(
                t.kind,
                SyntaxKind::Ident | SyntaxKind::IntLit | SyntaxKind::RParen | SyntaxKind::RBracket
            )
        })
    {
        return true;
    }
    needs_space(prev2, prev, tok, depth > 0, in_slice)
}

fn mapping_spacing(tokens: &[&Token], i: usize) -> Option<bool> {
    use SyntaxKind as K;
    let prev = tokens[i - 1];
    let current = tokens[i];
    let sign = matches!(current.kind, K::Plus | K::Minus);
    if prev.kind == K::RBracket && sign && tokens.get(i + 1)?.kind == K::Question {
        return Some(false);
    }
    let start = i - usize::from(prev.text == "readonly");
    if matches!(&tokens[start..], [modifier, open, key, op, ..]
        if modifier.text == "readonly" && open.kind == K::LBracket
            && key.kind == K::Ident && op.kind == K::KwIn)
    {
        return Some(start < i || !matches!(prev.kind, K::Plus | K::Minus));
    }
    None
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
    let dimensionless = first.kind == SyntaxKind::IntLit
        && first.text == "1"
        && tokens
            .get(lt_idx + 2)
            .is_some_and(|t| t.kind == SyntaxKind::Slash);
    if first.kind != SyntaxKind::Ident && !dimensionless {
        return false;
    }
    let mut i = lt_idx + 1;
    let mut has_ident = false;
    while i < tokens.len() {
        match tokens[i].kind {
            SyntaxKind::Gt => return has_ident,
            SyntaxKind::Ident => {
                has_ident = true;
                i += 1;
            }
            SyntaxKind::Star
            | SyntaxKind::Slash
            | SyntaxKind::Caret
            | SyntaxKind::Minus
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
            | SyntaxKind::Pipe
            | SyntaxKind::Amp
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

    if matches!(cur.kind, K::Comment | K::DocComment) || must_separate_dots(prev.kind, cur.kind) {
        return true;
    }
    if is_tight_punct_pair(prev.kind, cur.kind, in_slice_brackets) {
        return false;
    }
    if let Some(space) = brace_or_opener_space(prev.kind, cur.kind) {
        return space;
    }
    if is_unary_minus_pair(prev2, prev.kind, cur.kind) {
        return false;
    }
    !(in_angle && (is_angle_tight_op(prev.kind) || is_angle_tight_op(cur.kind)))
}

fn index_domain(tokens: &[&Token], idx: usize) -> bool {
    use SyntaxKind as K;
    idx >= 3
        && matches!(
            &tokens[idx - 3..],
            [open, binder, colon, domain, close, field, ..]
                if open.kind == K::LBracket && binder.kind == K::Ident
                    && colon.kind == K::Colon && domain.text == "text"
                    && close.kind == K::RBracket && field.kind == K::Colon
        )
}

fn must_separate_dots(prev: SyntaxKind, cur: SyntaxKind) -> bool {
    use SyntaxKind as K;
    let prev_is_dot = matches!(prev, K::Dot | K::DotDot | K::DotDotEq | K::DotDotDot);
    let cur_is_dot = matches!(cur, K::Dot | K::DotDot | K::DotDotEq | K::DotDotDot);
    (prev_is_dot && cur_is_dot)
        || (prev == K::DotDot && matches!(cur, K::Eq | K::EqEq | K::FatArrow))
}

fn is_tight_punct_pair(prev: SyntaxKind, cur: SyntaxKind, in_slice_brackets: bool) -> bool {
    use SyntaxKind as K;
    (prev == K::Colon && in_slice_brackets)
        || matches!(
            prev,
            K::At
                | K::Dot
                | K::DotDot
                | K::DotDotEq
                | K::DotDotDot
                | K::Bang
                | K::Tilde
                | K::LParen
                | K::LBracket
        )
        || matches!(
            cur,
            K::Comma
                | K::Colon
                | K::Dot
                | K::DotDot
                | K::DotDotEq
                | K::Question
                | K::RParen
                | K::RBracket
        )
}

fn brace_or_opener_space(prev: SyntaxKind, cur: SyntaxKind) -> Option<bool> {
    use SyntaxKind as K;
    if prev == K::LBrace {
        return Some(cur != K::RBrace);
    }
    if cur == K::RBrace {
        return Some(prev != K::LBrace);
    }
    if cur == K::LParen {
        return Some(!matches!(
            prev,
            K::Ident | K::KwFn | K::RParen | K::RBracket
        ));
    }
    if cur == K::LBracket {
        return Some(!matches!(
            prev,
            K::Ident | K::RParen | K::RBracket | K::StringLit | K::RawStringLit | K::Question
        ));
    }
    None
}

fn is_unary_minus_pair(prev2: Option<&Token>, prev: SyntaxKind, cur: SyntaxKind) -> bool {
    use SyntaxKind as K;
    prev == K::Minus
        && is_unary_minus_ctx(prev2)
        && matches!(
            cur,
            K::IntLit | K::FloatLit | K::DecLit | K::Ident | K::LParen
        )
}

fn is_angle_tight_op(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::Slash | SyntaxKind::Caret | SyntaxKind::Star
    )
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
                | K::Amp
                | K::Pipe
                | K::Tilde
                | K::AmpAmp
                | K::PipePipe
                | K::Question
                | K::FatArrow
                | K::KwReturn
                | K::KwYield
                | K::KwOr,
        )
    )
}

#[test]
fn closing_angle_must_balance_the_type_arguments() {
    for (source, expected) in [
        ("<T>", true),
        ("<List<T>>", true),
        ("<List<T>", false),
        ("<>", false),
        ("<b+c", false),
    ] {
        let (tokens, _) = crate::lexer::lex(source, "type.prpl");
        let refs = tokens.iter().collect::<Vec<_>>();
        assert_eq!(has_type_arg_gt(&refs, 0), expected, "{source}");
    }
}

#[test]
fn unit_powers_and_dimensionless_numerators_stay_canonical() {
    let source = "let k: float<1/s^2> = 4.0<1/s^2>\nlet c: float<1/s> = 0.2<1/s>\nlet a = 1.0<m*s^-2>\nlet cmp = 1 < 2\n";
    let formatted = format_source_checked(source, "science.prpl").expect("valid formatted output");
    assert_eq!(formatted, source);
    assert_eq!(format_source(&formatted), formatted);
}
