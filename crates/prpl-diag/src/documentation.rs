//! Documentation diagnostics.

use crate::Diagnostic;

/// Report a suite without executable documentation.
pub fn no_lessons(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        1,
        "no documentation tests found",
        "A document needs a passing example.",
        "Add an @doc test and run the generator again.",
    )
}

/// Report a lesson absent from the source or its curriculum.
pub fn missing_lesson(source: &str, target: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        1,
        format!("missing lesson '{target}'"),
        "The curriculum and executable lesson targets must match.",
        "Restore the missing lesson in the named file.",
    )
}

/// Report an unreadable or malformed curriculum.
pub fn invalid_curriculum(source: &str, detail: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        1,
        "cannot load the lesson curriculum",
        detail,
        "Provide a TOML lessons array containing the required targets.",
    )
}

/// Report a README request with no executable README sections.
pub fn missing_readme_test(source: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        1,
        "no README documentation tests",
        "A README needs at least one passing example.",
        "Add a test with an @doc target under 00-readme/.",
    )
}

/// Report a failing application in the generated first-project guide.
pub fn starter_execution(status: i32) -> Diagnostic {
    doc_test_failure(
        "main.prpl",
        1,
        "starter application",
        &format!("exit code {status}"),
    )
}

/// Report an absent starter test before documentation can be written.
pub fn missing_starter_test() -> Diagnostic {
    doc_test_failure(
        "main_test.prpl",
        1,
        "starter application",
        "no starter test was found",
    )
}

/// Missing doc prose.
pub fn missing_doc_prose(source: impl Into<String>, source_line: usize, test: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        source_line,
        format!("@doc test '{test}' is missing /// prose"),
        "Every @doc test must have plain-English /// documentation above it.",
        "Add one or more /// lines above the @doc decorator.",
    )
}

/// Doc target.
pub fn doc_target(source: impl Into<String>, source_line: usize, target: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E039,
        source,
        source_line,
        format!("invalid or duplicate @doc target '{target}'"),
        "Each @doc target must be a unique relative slug inside the workspace.",
        "Choose a unique relative @doc path without '..'.",
    )
}

/// Doc sentence length.
pub fn doc_sentence_length(
    source: impl Into<String>,
    source_line: usize,
    words: usize,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E038,
        source,
        source_line,
        format!("/// sentence has {words} words (limit is 20)"),
        "PRPL documentation follows ASD-STE100 plain-English rules.",
        "Split the sentence into shorter sentences of at most 20 words.",
    )
}

/// Doc test failure.
pub fn doc_test_failure(
    source: impl Into<String>,
    source_line: usize,
    test: &str,
    detail: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        source_line,
        format!("doc test '{test}' failed: {detail}"),
        "Documentation is generated only when every E2E doc test passes.",
        "Fix the failing test before regenerating docs.",
    )
}

/// Missing kb.
pub fn missing_kb(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        source_line,
        "kb.toml is missing",
        "The book needs its section titles and order.",
        "Add kb.toml with [book] title and [sections].",
    )
}

/// Invalid kb.
pub fn invalid_kb(source: impl Into<String>, source_line: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        source_line,
        "kb.toml is not valid TOML",
        "The book manifest could not be parsed.",
        "Fix the TOML syntax in kb.toml.",
    )
}

/// Section form.
pub fn section_form(source: impl Into<String>, source_line: usize, folder: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E038,
        source,
        source_line,
        format!("the section {folder} has the wrong form"),
        "Each part is two digits, a dash, and lowercase words.",
        "Write a section like \"03-loops\".",
    )
}

/// Path form.
pub fn path_form(source: impl Into<String>, source_line: usize, s: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E038,
        source,
        source_line,
        format!("the doc path part {s} has the wrong form"),
        "Each part is two digits, a dash, and lowercase words.",
        "Write a part like \"03-loops\".",
    )
}

/// Missing section.
pub fn missing_section(source: impl Into<String>, source_line: usize, folder: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E037,
        source,
        source_line,
        format!("the section {folder} is not in kb.toml"),
        "Every folder of the book needs a title in kb.toml.",
        format!("Add \"{folder}\" = \"Title\" under [sections]."),
    )
}

/// Repeated path.
pub fn repeated_path(source: impl Into<String>, source_line: usize, doc_path: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E038,
        source,
        source_line,
        format!("two pages use the path {doc_path}"),
        "Each doc page must have a unique path.",
        "Give each page its own path.",
    )
}

/// Repeated section number.
pub fn repeated_section_number(
    source: impl Into<String>,
    source_line: usize,
    num_slot: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E038,
        source,
        source_line,
        format!("two pages have the number {num_slot} in one section"),
        "Each page in a section needs its own two-digit number.",
        "Give each page its own number.",
    )
}

/// Missing title.
pub fn missing_title(
    source: impl Into<String>,
    source_line: usize,
    declaration: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E039,
        source,
        source_line,
        format!("the doc test \"{declaration}\" has no title"),
        "The first /// line must be a heading.",
        "Add /// # Title above the test.",
    )
}

/// Sentence limit.
pub fn sentence_limit(source: impl Into<String>, source_line: usize, bad_sent: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E039,
        source,
        source_line,
        "a doc sentence has more than 20 words",
        format!("The sentence is: {bad_sent}"),
        "Split it into two sentences.",
    )
}
