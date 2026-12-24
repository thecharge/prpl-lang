//! Required executable lessons for a documentation suite.

use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Reviewed targets for one documentation source.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LessonManifest {
    /// Each target must correspond to exactly one passing documentation test.
    pub lessons: BTreeSet<String>,
    /// Also publish the project syntax reference from its passing lessons.
    #[serde(default)]
    pub syntax_reference: bool,
}

/// Published syntax reference consumed by the website and release bundle.
pub const SYNTAX_REFERENCE: &str = "docs/PRPL-Syntax.md";

/// Inline syntax programs have no separate chapter on disk.
pub const SYNTAX_PROGRAMS: &str = "syntax/";

/// Render the recipe, output and identity of a passing example.
pub fn verified_example(recipe: &str, output: &str, name: &str, fingerprint: &str) -> String {
    format!(
        include_str!("../templates/lesson-example.md.in"),
        recipe = recipe,
        output = output.trim_end(),
        name = name,
        fingerprint = fingerprint
    )
    .trim_end()
    .to_owned()
}

/// Fill each syntax example with its executed recipe and captured output.
pub fn syntax_reference(example: impl Fn(&str) -> Option<String>) -> Result<String, &'static str> {
    let mut page = String::new();
    for line in include_str!("../templates/syntax.md.in").lines() {
        if let Some(target) = line.strip_prefix("@lesson ") {
            page.push_str(&example(target).ok_or(target)?);
        } else {
            page.push_str(line);
        }
        page.push('\n');
    }
    Ok(page)
}

impl LessonManifest {
    /// Locate the curriculum next to its test source.
    pub fn path(source: &Path) -> PathBuf {
        source.with_extension("lessons.toml")
    }

    /// Read the manifest schema without interpreting generated Markdown.
    pub fn parse(source: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(source)
    }
}

/// Published built-in guide generated after all catalog examples pass.
pub const BUILTIN_REFERENCE: &str = "docs/guides/stdlib-reference.md";

/// Render offline output next to the separately checked loopback example.
pub fn clock_reference(source: &str, output: &str) -> String {
    format!(
        include_str!("../templates/clock-reference.md.in"),
        source = source,
        output = output.trim_end()
    )
}

/// Render validated operations and their compiler-owned diagnostics.
pub fn validation_reference(rows: &str, diagnostics: &str) -> String {
    format!(
        include_str!("../templates/validation-reference.md.in"),
        rows = rows,
        diagnostics = diagnostics
    )
}

/// Show a tested call with its registered signature and captured output.
pub fn builtin_example(
    name: &str,
    signature: &str,
    lesson: &str,
    source: &str,
    output: &str,
) -> String {
    format!(
        concat!(include_str!("../templates/builtin-example.md.in"), "\n"),
        name = name,
        signature = signature,
        lesson = lesson,
        source = source.trim_end(),
        output = output.trim_end()
    )
}

/// Combine the tested programs and the registered member tables.
pub fn builtin_reference(examples: &str, types: &str, modules: &str, recipes: &str) -> String {
    format!(
        include_str!("../templates/builtin-guide.md.in"),
        examples = examples,
        types = types,
        modules = modules.trim_end(),
        recipes = recipes.trim_end()
    )
}

/// Render the tested invocation of a standard module.
pub fn module_example(module: &str, lesson: &str, source: &str, output: &str) -> String {
    format!(
        concat!(include_str!("../templates/module-example.md.in"), "\n"),
        module = module,
        lesson = lesson,
        source = source,
        output = output.trim_end()
    )
}
