//! Project files used by the CLI and the executable quickstart.

use std::borrow::Cow;
use std::path::Path;

/// Source shared by the application and its generated unit test.
pub const GREETING: &str = include_str!("../templates/starter/greeting.prpl");
/// Entry point written by project initialization.
pub const MAIN: &str = include_str!("../templates/starter/main.prpl");
/// Executable unit test written by project initialization.
pub const UNIT: &str = include_str!("../templates/starter/main_test.prpl");

/// Derive the starter package name from its destination directory.
pub fn package_name(directory: &Path) -> String {
    directory
        .file_name()
        .and_then(|part| part.to_str())
        .unwrap_or("my_prpl_app")
        .replace(['-', ' '], "_")
}

/// Assemble the starter files, sharing the greeting between the application and its test.
pub fn files(name: &str) -> [(&'static str, Cow<'static, str>); 5] {
    [
        (
            prpl_constants::MANIFEST_FILE,
            super::manifest::starter_manifest(name)
                .replace("level = 1", "level = 2")
                .into(),
        ),
        ("main.prpl", MAIN.into()),
        ("greeting.prpl", GREETING.into()),
        ("main_test.prpl", UNIT.into()),
        (
            ".gitignore",
            include_str!("../templates/starter/gitignore").into(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_use_the_last_normal_component() {
        for (directory, expected) in [
            ("project/my-demo app/", "my_demo_app"),
            ("demo/.", "demo"),
            ("", "my_prpl_app"),
            (".", "my_prpl_app"),
            ("demo/..", "my_prpl_app"),
            ("plain", "plain"),
        ] {
            assert_eq!(package_name(Path::new(directory)), expected);
        }
    }

    #[cfg(unix)]
    #[test]
    fn non_unicode_directory_uses_the_starter_default() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let name = OsStr::from_bytes(b"demo\xff");
        assert_eq!(package_name(Path::new(name)), "my_prpl_app");
    }
}
