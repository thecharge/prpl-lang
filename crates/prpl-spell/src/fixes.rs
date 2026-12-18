//! Plan source edits before changing any identifier or its references.

use crate::{SpellChecker, SpellIssue, match_case};
use prpl_diag::Diagnostic;
use prpl_syntax::{RESERVED_KEYWORDS, SyntaxKind, Token, interpolation_ranges, lex};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn source_tokens(source: &str, file: &str) -> Vec<Token> {
    let (mut tokens, _) = lex(source, file);
    let mut strings: Vec<_> = tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| (token.kind == SyntaxKind::StringLit).then_some(index))
        .collect();
    while let Some(index) = strings.pop() {
        let token = &tokens[index];
        let start = token.span.start;
        for expression in interpolation_ranges(&token.text) {
            let offset = start + expression.start;
            let (nested, _) = lex(&source[offset..start + expression.end], file);
            for mut child in nested {
                if child.kind == SyntaxKind::StringLit {
                    strings.push(tokens.len());
                }
                child.span.start += offset;
                child.span.end += offset;
                tokens.push(child);
            }
        }
    }
    tokens.sort_by_key(|token| token.span.start);
    tokens
}

impl SpellIssue {
    /// One safe, case-preserving replacement, when the dictionary is unambiguous.
    pub fn replacement(&self) -> Option<String> {
        let [word] = self.suggestions.as_slice() else {
            return None;
        };
        if word.contains(' ') && self.kind == "identifier" {
            return None;
        }
        Some(match_case(&self.word, word))
    }
}

fn replaced(source: &str, issues: &[&SpellIssue], base: usize) -> (String, usize) {
    let mut updated = String::new();
    let mut cursor = 0;
    let mut count = 0;
    for issue in issues {
        let Some(replacement) = issue.replacement() else {
            continue;
        };
        let Some(start) = issue.start.checked_sub(base) else {
            continue;
        };
        let Some(end) = issue.end.checked_sub(base) else {
            continue;
        };
        if start < cursor || source.get(start..end) != Some(issue.word.as_str()) {
            continue;
        }
        updated.push_str(&source[cursor..start]);
        updated.push_str(&replacement);
        cursor = end;
        count += 1;
    }
    updated.push_str(&source[cursor..]);
    (updated, count)
}

fn check_names(source: &str, issues: &[&SpellIssue]) -> Result<(), Box<Diagnostic>> {
    let Some(first) = issues.iter().find(|i| i.kind == "identifier") else {
        return Ok(());
    };
    let mut scope = Vec::new();
    let mut names: BTreeMap<String, BTreeSet<(Vec<usize>, String)>> = BTreeMap::new();
    for token in source_tokens(source, &first.file) {
        match token.kind {
            SyntaxKind::LBrace => scope.push(token.span.start),
            SyntaxKind::RBrace => {
                scope.pop();
            }
            SyntaxKind::Ident => {
                let from = issues.partition_point(|issue| issue.start < token.span.start);
                let length = issues[from..].partition_point(|issue| issue.end <= token.span.end);
                let (name, _) =
                    replaced(&token.text, &issues[from..from + length], token.span.start);
                let previous = names.entry(name.clone()).or_default();
                if RESERVED_KEYWORDS.contains(&name.as_str())
                    || previous.iter().any(|(other, original)| {
                        original != &token.text
                            && (other.starts_with(&scope) || scope.starts_with(other))
                    })
                {
                    let line = 1 + source[..token.span.start]
                        .bytes()
                        .filter(|byte| *byte == b'\n')
                        .count();
                    return Err(Box::new(prpl_diag::spelling::name_collision(
                        &first.file,
                        line,
                        &name,
                    )));
                }
                previous.insert((scope.clone(), token.text));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Group each spelling correction with the references it changes in the open document.
pub fn editor_corrections<'a>(source: &str, issues: &'a [SpellIssue]) -> Vec<Vec<&'a SpellIssue>> {
    let mut groups = Vec::new();
    let mut identifiers: BTreeMap<(String, usize), Vec<&SpellIssue>> = BTreeMap::new();
    let tokens = source_tokens(source, "");
    let names: Vec<_> = tokens
        .iter()
        .filter(|token| token.kind == SyntaxKind::Ident)
        .collect();
    for issue in issues.iter().filter(|issue| issue.replacement().is_some()) {
        if issue.kind != "identifier" {
            groups.push(vec![issue]);
            continue;
        }
        let next = names.partition_point(|token| token.span.end <= issue.start);
        if let Some(token) = names
            .get(next)
            .filter(|token| token.span.start <= issue.start && issue.end <= token.span.end)
        {
            identifiers
                .entry((token.text.clone(), issue.start - token.span.start))
                .or_default()
                .push(issue);
        }
    }
    groups.extend(
        identifiers
            .into_values()
            .filter(|references| check_names(source, references).is_ok()),
    );
    groups
}

impl SpellChecker {
    /// Reject edits that would merge names in overlapping scopes.
    ///
    /// # Errors
    /// Returns the collision diagnostic before applying any source edits.
    pub fn checked_fixes(
        &self,
        source: &str,
        issues: &[SpellIssue],
    ) -> Result<(String, usize), Box<Diagnostic>> {
        let mut ordered: Vec<_> = issues.iter().collect();
        ordered.sort_by_key(|issue| issue.start);
        check_names(source, &ordered)?;
        Ok(replaced(source, &ordered, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typo(start: usize) -> SpellIssue {
        SpellIssue {
            file: "test.prpl".into(),
            line: 1,
            column: start + 1,
            start,
            end: start + 5,
            word: "coutn".into(),
            kind: "identifier".into(),
            suggestions: vec!["count".into()],
        }
    }

    #[test]
    fn stale_and_overlapping_edits_cannot_replace_other_words() {
        let mut issue = typo(0);
        assert_eq!(replaced("other", &[&issue], 0), ("other".to_owned(), 0));
        assert_eq!(
            replaced("coutn", &[&issue, &issue], 0),
            ("count".to_owned(), 1)
        );
        issue.suggestions = vec!["a count".into()];
        assert_eq!(issue.replacement(), None);
        issue.kind = "comment".into();
        assert_eq!(issue.replacement().as_deref(), Some("a count"));
    }

    #[test]
    fn spelling_collisions_report_the_original_line_and_reference_group() {
        let source = "coutn\n\ncount";
        let issue = typo(0);
        let failure = check_names(source, &[&issue]).unwrap_err();
        assert_eq!(failure.line, 3);
        let source = "let my_coutn = 1\nprint(my_coutn)";
        let issues: Vec<_> = source
            .match_indices("coutn")
            .map(|(start, _)| typo(start))
            .collect();
        let groups = editor_corrections(source, &issues);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
        assert!(check_names("coutn_coutn count_count", &[&typo(0), &typo(6)]).is_err());
        let repeated = [typo(0), typo(8)];
        let grouped = editor_corrections("coutn + coutn", &repeated);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].len(), 2);
        let source = "coutn second";
        let mut bad = typo(0);
        bad.end = source.len();
        assert!(editor_corrections(source, &[bad]).is_empty());
    }

    #[test]
    fn references_in_sibling_blocks_do_not_collide() {
        for (src, valid) in [
            ("{ count } { coutn }", true),
            ("count\n\n{ coutn }", false),
            ("{ count } coutn", false),
        ] {
            let issue = typo(src.find("coutn").unwrap());
            assert_eq!(check_names(src, &[&issue]).is_ok(), valid, "{src}");
        }
    }
}

#[test]
fn interpolated_bindings_keep_absolute_utf8_offsets() {
    let source = r#"print("🌍 {first} {"nested {second}"}")"#;
    let tokens = source_tokens(source, "interpolation.prpl");
    for name in ["first", "second"] {
        let token = tokens.iter().find(|t| t.text == name).unwrap();
        assert_eq!(&source[token.span.start..token.span.end], name);
    }
}
