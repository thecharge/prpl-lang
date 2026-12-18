//! Spelling diagnostics.

use crate::Diagnostic;

/// Misspelled word.
pub fn misspelled_word(
    source: impl Into<String>,
    source_line: usize,
    word: &str,
    region: &str,
    word_line: usize,
    column: usize,
    fix: impl Into<String>,
) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W010,
        source,
        source_line,
        format!("possible spelling error '{word}' in {region}"),
        format!("Word '{word}' at line {word_line} column {column} looks misspelled."),
        fix,
    )
}

/// Report a spelling edit that would capture another name.
pub fn name_collision(file: &str, line: usize, target: &str) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W010,
        file,
        line,
        format!("cannot safely rename this identifier to '{target}'"),
        format!("The corrected name '{target}' is reserved or already in use."),
        "Choose a distinct name and update its references before running the spelling fix again.",
    )
}

/// Display name shared by editor spelling actions.
pub fn action_title(original: &str, replacement: &str) -> String {
    format!("PRPL Spell (W010): Replace '{original}' with '{replacement}'")
}

/// Explain why a caller and declaration must change together.
pub fn partial_rename(file: &str, line: usize, name: &str) -> Diagnostic {
    Diagnostic::warning(
        crate::code::W010,
        file,
        line,
        format!("cannot safely rename '{name}' across modules"),
        "The declaration and its references must use the same spelling.",
        "Check dictionary exclusions and run the spelling fix from the workspace root.",
    )
}
