//! Deterministic entry points for directory checks and test discovery.
use prpl_diag::Diagnostic;
use prpl_pkg::manifest::{has_manifest, load_runtime_settings};
use std::path::{Component, Path, PathBuf};

pub(crate) struct Directory {
    sources: Vec<PathBuf>,
    declared: Option<PathBuf>,
    package: bool,
}

impl Directory {
    pub fn read(dir: &Path) -> Result<Self, Vec<Diagnostic>> {
        let package = has_manifest(dir);
        let declared = if package {
            load_runtime_settings(dir)
                .map_err(|error| vec![*error])?
                .package
                .and_then(|identity| identity.entry)
                .map(|entry| resolve_entry(dir, &entry))
                .transpose()?
        } else {
            None
        };
        let file = dir.display().to_string();
        let error = |e| vec![prpl_diag::driver::source_read(&file, 1, &file, &e)];
        let mut sources = Vec::new();
        for entry in std::fs::read_dir(dir).map_err(error)? {
            let path = entry.map_err(error)?.path();
            if path.extension().is_some_and(|s| s == "prpl") && !path.is_dir() {
                sources.push(path);
            }
        }
        sources.sort();
        Ok(Self {
            sources,
            declared,
            package,
        })
    }

    pub fn checks(&self) -> Vec<PathBuf> {
        if !self.package {
            return self.sources.clone();
        }
        // A packaged entry links its ordinary siblings. Test files are separate
        // roots, never transitive inputs of a production build.
        let mut roots = self.tests();
        if let Some(path) = self.declared.clone().or_else(|| self.entry())
            && !roots.contains(&path)
        {
            roots.insert(0, path);
        }
        roots
    }

    fn entry(&self) -> Option<PathBuf> {
        self.sources
            .iter()
            .filter(|path| !test_file(path))
            .min_by_key(|path| match path.file_name().and_then(|s| s.to_str()) {
                Some("main.prpl") => 0,
                Some("lib.prpl") => 1,
                _ => 2,
            })
            .cloned()
    }

    pub fn tests(&self) -> Vec<PathBuf> {
        self.sources
            .iter()
            .filter(|path| test_file(path) || has_inline_tests(path))
            .cloned()
            .collect()
    }

    pub fn fuzz_targets(&self) -> Vec<PathBuf> {
        let non_tests: Vec<PathBuf> = self
            .sources
            .iter()
            .filter(|path| !test_file(path))
            .cloned()
            .collect();
        if non_tests.is_empty() {
            self.sources.clone()
        } else {
            non_tests
        }
    }
}

fn test_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.ends_with("_test.prpl"))
}

fn has_inline_tests(path: &Path) -> bool {
    let Ok(source) = std::fs::read_to_string(path) else {
        return false;
    };
    if !source.contains("test") {
        return false;
    }
    let parsed = prpl_syntax::parse(&source, &path.display().to_string());
    parsed
        .program
        .items
        .iter()
        .any(|item| matches!(item, prpl_syntax::ast::Item::TestDecl(_)))
}

fn resolve_entry(dir: &Path, entry: &str) -> Result<PathBuf, Vec<Diagnostic>> {
    let relative = Path::new(entry);
    let path = dir.join(relative);
    if relative.extension().is_some_and(|s| s == "prpl")
        && relative
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && path.is_file()
        && let (Ok(root), Ok(target)) = (dir.canonicalize(), path.canonicalize())
        && target.starts_with(root)
    {
        return Ok(path);
    }
    let file = dir.join(prpl_constants::MANIFEST_FILE);
    Err(vec![prpl_diag::testing::invalid_entry(
        &file.display().to_string(),
        entry,
    )])
}

pub(crate) fn check(path: &Path, args: &[String]) -> Vec<Diagnostic> {
    let paths = if path.is_dir() {
        let dir = match Directory::read(path) {
            Ok(dir) => dir,
            Err(diags) => return diags,
        };
        dir.checks()
    } else {
        vec![path.to_owned()]
    };
    if paths.is_empty() {
        return vec![prpl_diag::testing::no_sources(&path.display().to_string())];
    }
    let generated = crate::commands_core::find_flag_value(args, "--profile") == Some("generated");
    let mut diagnostics = Vec::new();
    let mut seen = std::collections::BTreeSet::<(PathBuf, usize, String, String)>::new();
    for file in paths {
        let dir = file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let level = crate::commands_core::resolve_effective_level(args, dir);
        let found = match crate::package_check::check_package_with_profile(
            &file, level, false, generated,
        ) {
            Ok(package) => package.diagnostics,
            Err(errors) => errors,
        };
        for diag in found {
            let canon = Path::new(&diag.file)
                .canonicalize()
                .unwrap_or_else(|_| PathBuf::from(&diag.file));
            if seen.insert((canon, diag.line, diag.code.clone(), diag.message.clone())) {
                diagnostics.push(diag);
            }
        }
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_discovers_inline_and_suffix_tests_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main.prpl");
        let helper = dir.path().join("helper.prpl");
        let extra = dir.path().join("extra_test.prpl");
        std::fs::write(&main, "test `inline` { assert(true, `ok`) }\n").unwrap();
        std::fs::write(&helper, "fn f(): int { return 1 }\n").unwrap();
        std::fs::write(&extra, "test `suffix` { assert(true, `ok`) }\n").unwrap();
        let discovered = Directory::read(dir.path()).unwrap().tests();
        assert_eq!(discovered, vec![extra, main]);
    }
}
