//! Render package release tags and changelogs from release configuration.

use std::fmt::Write as _;

const CHANGELOG_HEADER: &str = "# Changelog\n\n";

/// Reasons shown by the package version planner and included in changelog entries.
pub mod reason {
    macro_rules! named_reasons {
        ($($function:ident => $prefix:literal),+ $(,)?) => {
            $(
                #[doc = concat!($prefix, " with its public name.")]
                pub fn $function(name: &str) -> String {
                    format!(concat!($prefix, " {}."), name)
                }
            )+
        };
    }

    named_reasons! {
        removed_function => "Removed exported function",
        removed_overload => "Removed an overload of function",
        added_overload => "Added a new overload for function",
        added_function => "Added exported function",
        changed_stage => "Changed stage schema on function",
        changed_return_type => "Changed return type of function",
        widened_errors => "Widened error union returned by function",
        narrowed_errors => "Narrowed error union returned by function",
        removed_parameter => "Removed a parameter from function",
        changed_parameter_type => "Changed parameter type on function",
        narrowed_limit => "Narrowed input parameter limit on function",
        widened_limit => "Widened input parameter limit on function",
        added_optional_parameter => "Added optional parameter to function",
        added_required_parameter => "Added required parameter to function",
        removed_type => "Removed exported type",
        changed_type => "Changed exported type or layout",
        added_type => "Added exported type",
        removed_constant => "Removed exported constant",
        changed_constant => "Changed type of exported constant",
        added_constant => "Added exported constant",
        added_capability => "Added required capability",
        removed_backend => "Dropped supported memory backend",
        added_backend => "Added supported memory backend",
    }

    /// Release note for this package change.
    pub const EXPANDED_FILESYSTEM: &str = "Expanded required filesystem capability.";

    /// Release note for this package change.
    pub const WEAKENED_STORAGE: &str = "Weakened zero_storage_safe guarantee to false.";

    /// Release note for this package change.
    pub const WEAKENED_SPILL: &str = "Weakened spill_policy from forbid.";

    /// Release note for this package change.
    pub const HIGHER_BUMP: &str = "Changes require a higher SemVer bump.";

    /// Release note for this package change.
    pub const INTERNAL_FIXES: &str = "Internal fixes with unchanged public API.";
}

/// Expand release tag placeholders without interpreting the package name as a template.
pub fn render_tag(mut template: &str, name: &str, version: &str) -> String {
    let mut tag = String::new();
    while let Some((literal, suffix)) = template.split_once('{') {
        tag.push_str(literal);
        if let Some(tail) = suffix.strip_prefix("name}") {
            tag.push_str(name);
            template = tail;
        } else if let Some(tail) = suffix.strip_prefix("version}") {
            tag.push_str(version);
            template = tail;
        } else {
            tag.push('{');
            template = suffix;
        }
    }
    tag.push_str(template);
    tag
}

/// Render one changelog section for the selected tag.
pub fn changelog_entry(tag: &str, reasons: &[String]) -> String {
    let mut entry = format!("## {tag}\n\n");
    for reason in reasons {
        let _ = writeln!(entry, "- {reason}");
    }
    entry.push('\n');
    entry
}

/// Prepend an entry. Return no change when retrying the same release.
pub fn prepend_entry(existing: &str, entry: &str) -> Option<String> {
    let rest = existing.strip_prefix(CHANGELOG_HEADER).unwrap_or(existing);
    (!rest.starts_with(entry)).then(|| format!("{CHANGELOG_HEADER}{entry}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_data_is_never_expanded_as_a_second_template() {
        assert_eq!(
            render_tag("{name}-{version}/{name}", "a{version}", "2"),
            "a{version}-2/a{version}"
        );
        assert_eq!(
            render_tag("v{other}/{{version}}/{", "a", "1"),
            "v{other}/{1}/{"
        );
    }

    #[test]
    fn sections_preserve_earlier_content_and_retry_once() {
        let entry = changelog_entry("v2", &["Fixed bounds.".to_owned()]);
        assert_eq!(entry, "## v2\n\n- Fixed bounds.\n\n");
        let first = prepend_entry("", &entry).unwrap();
        assert_eq!(first, "# Changelog\n\n## v2\n\n- Fixed bounds.\n\n");
        assert_eq!(prepend_entry(&first, &entry), None);
        for prior in ["older\n", "# Changelog\n\nolder\n"] {
            assert_eq!(
                prepend_entry(prior, &entry),
                Some(format!("{first}older\n"))
            );
        }
    }
}
